//! Our own MPEG-4 Part 2 video decoder (ISO/IEC 14496-2): the format of Xvid and DivX 4/5/6 files.
//!
//! Written from the standard. Covers the Simple and Advanced Simple profiles as those encoders use
//! them: I, P and B pictures, 4 vectors per macroblock, half and quarter sample motion, AC/DC
//! prediction, both quantisation methods (with custom matrices), resync markers, "packed" AVI
//! streams (a P and a B picture in one chunk), global motion (GMC, close to but not bit-exact with
//! the standard's warp) and interlaced coding (field DCT and field motion; a direct-mode B
//! macroblock whose co-located one used field motion is predicted as a frame macroblock).
//! Not covered: data partitioning, shaped objects, scalability; such a stream fails with a plain
//! error.

mod bits;
mod headers;
mod mc;
mod tables;

use bits::Bits;
use craft_video::frame::{ColorFamily, Plane as FPlane, Samples, Subsampling, VideoFrame};
use headers::{Res, Vol, Vop, VopType};
use mc::Plane;
use std::collections::BinaryHeap;
use std::cmp::Reverse;

/// Biggest picture (in macroblocks) accepted: 8192 × 8192.
const MAX_MBS: usize = 512 * 512;

#[derive(Clone)]
struct Picture {
    y: Plane,
    u: Plane,
    v: Plane,
}

impl Picture {
    fn new(vol: &Vol) -> Picture {
        let (mbw, mbh) = mb_size(vol);
        let (w, h) = (vol.width as usize, vol.height as usize);
        Picture {
            y: Plane::new(mbw * 16, mbh * 16, w, h),
            u: Plane::new(mbw * 8, mbh * 8, w.div_ceil(2), h.div_ceil(2)),
            v: Plane::new(mbw * 8, mbh * 8, w.div_ceil(2), h.div_ceil(2)),
        }
    }

    fn plane(&self, b: usize) -> &Plane {
        match b {
            0..=3 => &self.y,
            4 => &self.u,
            _ => &self.v,
        }
    }

    fn plane_mut(&mut self, b: usize) -> &mut Plane {
        match b {
            0..=3 => &mut self.y,
            4 => &mut self.u,
            _ => &mut self.v,
        }
    }
}

fn mb_size(vol: &Vol) -> (usize, usize) {
    ((vol.width as usize).div_ceil(16), (vol.height as usize).div_ceil(16))
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum MbKind {
    #[default]
    Intra,
    Inter,
    Inter4v,
    /// Not coded in a P picture.
    Skipped,
}

/// What a reference picture keeps of each macroblock for the B pictures that follow it.
#[derive(Clone, Copy, Default)]
struct MbInfo {
    kind: MbKind,
    mv: [[i32; 2]; 4],
}

/// AC/DC prediction data of one 8 × 8 block of the current picture.
#[derive(Clone, Copy, Default)]
struct IntraBlock {
    /// Packet number + 1 of an intra block of this picture (0 = not available for prediction).
    packet: u32,
    dc: i32,
    row: [i32; 7],
    col: [i32; 7],
    qp: i32,
}

/// Motion vector prediction data of one 8 × 8 luma block of the current picture.
#[derive(Clone, Copy, Default)]
struct MvBlock {
    packet: u32,
    mv: [i32; 2],
}

pub struct Decoder {
    vol: Option<Vol>,
    /// The two most recent reference pictures (past, future) and the future one's macroblocks.
    past: Option<Picture>,
    future: Option<Picture>,
    future_info: Vec<MbInfo>,
    /// Display time of the references, for B-picture direct mode.
    time_base: u64,
    last_time_base: u64,
    future_time: i64,
    past_time: i64,
    /// A reference picture decoded but not shown yet (shown when the next reference arrives).
    held: Option<Picture>,
    /// Packet times waiting for a picture, smallest first.
    pending: BinaryHeap<Reverse<i64>>,
    /// Seen a packet with more than one picture: the stream is "packed", so an uncoded picture
    /// stands for nothing.
    packed: bool,
    // Per-picture scratch.
    intra: Vec<IntraBlock>,
    mvs: Vec<MvBlock>,
    info: Vec<MbInfo>,
    sar: Option<(u32, u32)>,
    /// The stream says it comes from DivX 5.0.0 build 413 (see [`Vop::parse`]).
    divx_413: bool,
    /// The last picture's time and the step before it.
    last_pts: Option<(i64, i64)>,
    /// Some encoders write the field DCT flag of every coded inter macroblock, also those without
    /// coefficients. Found out on the first picture that only decodes that way.
    dct_type_always: bool,
}

impl Decoder {
    /// A decoder; `extradata` holds the stream headers when the container keeps them apart (MP4, MKV).
    pub fn new(extradata: &[u8]) -> Res<Decoder> {
        let mut d = Decoder {
            vol: None,
            past: None,
            future: None,
            future_info: Vec::new(),
            time_base: 0,
            last_time_base: 0,
            future_time: 0,
            past_time: 0,
            held: None,
            pending: BinaryHeap::new(),
            packed: false,
            intra: Vec::new(),
            mvs: Vec::new(),
            info: Vec::new(),
            sar: None,
            divx_413: false,
            last_pts: None,
            dct_type_always: false,
        };
        if !extradata.is_empty() {
            let mut out = Vec::new();
            d.parse(extradata, &mut out)?;
        }
        Ok(d)
    }

    /// Decode one packet; returns the pictures now ready, in display order, each with a packet time.
    pub fn decode(&mut self, packet: &[u8], pts: i64) -> Res<Vec<VideoFrame>> {
        self.pending.push(Reverse(pts));
        // Bound the waiting list (a stream of uncoded pictures leaves times behind).
        while self.pending.len() > 16 {
            self.pending.pop();
        }
        let mut pics = Vec::new();
        let r = self.parse(packet, &mut pics);
        if let Err(e) = &r
            && std::env::var_os("FV_VIDEO_DEBUG").is_some()
        {
            eprintln!("mpeg4 packet {pts}: {e}");
        }
        let frames = pics.into_iter().map(|p| self.output(&p)).collect::<Res<Vec<_>>>()?;
        if frames.is_empty() {
            r?;
        }
        Ok(frames)
    }

    /// The picture still held back, at the end of the stream.
    pub fn flush(&mut self) -> Res<Vec<VideoFrame>> {
        match self.held.take() {
            Some(p) => Ok(vec![self.output(&p)?]),
            None => Ok(Vec::new()),
        }
    }

    fn output(&mut self, p: &Picture) -> Res<VideoFrame> {
        // No packet time left (the last picture of a packed stream): one step after the previous.
        let pts = self.pending.pop().map(|r| r.0).or_else(|| self.last_pts.map(|(t, step)| t + step));
        if let Some(t) = pts {
            let step = self.last_pts.map_or(1, |(prev, _)| (t - prev).max(1));
            self.last_pts = Some((t, step));
        }
        let plane = |pl: &Plane| -> Res<FPlane> {
            let mut v = Vec::with_capacity(pl.w * pl.h);
            for y in 0..pl.h {
                v.extend_from_slice(&pl.data[y * pl.stride..y * pl.stride + pl.w]);
            }
            FPlane::packed(pl.w as u32, pl.h as u32, 8, Samples::U8(v)).map_err(|e| e.to_string())
        };
        let mut f = VideoFrame::new(
            p.y.w as u32,
            p.y.h as u32,
            ColorFamily::YCbCr,
            Subsampling { x: 1, y: 1 },
            vec![plane(&p.y)?, plane(&p.u)?, plane(&p.v)?],
            None,
        )
        .map_err(|e| e.to_string())?;
        f.pts = pts;
        f.sar = self.sar;
        Ok(f)
    }

    fn parse(&mut self, data: &[u8], out: &mut Vec<Picture>) -> Res<()> {
        let mut pos = 0;
        let mut vops = 0;
        let mut result = Ok(());
        while let Some(sc) = bits::find_start_code(data, pos) {
            let Some(&code) = data.get(sc + 3) else { break };
            let body = &data[sc + 4..];
            let mut b = Bits::new(body);
            match code {
                0x20..=0x2F => {
                    let vol = Vol::parse(&mut b)?;
                    if mb_size(&vol).0 * mb_size(&vol).1 > MAX_MBS {
                        return Err("MPEG-4 picture too big".into());
                    }
                    self.sar = vol.par;
                    if self.vol.as_ref().is_none_or(|v| v.width != vol.width || v.height != vol.height) {
                        self.past = None;
                        self.future = None;
                        self.held = None;
                    }
                    self.vol = Some(vol);
                }
                0xB2 => {
                    // User data: the encoder's name and version.
                    let end = bits::find_start_code(body, 0).unwrap_or(body.len());
                    let text = &body[..end];
                    if text.starts_with(b"DivX") {
                        self.divx_413 = text.starts_with(b"DivX500Build413");
                    }
                }
                0xB6 => {
                    vops += 1;
                    if vops > 1 {
                        self.packed = true;
                    }
                    let r = self.picture(&mut b, out);
                    if r.is_err() {
                        result = r;
                    }
                    // The next start code comes after this picture's data.
                    pos = sc + 4 + (b.pos() / 8).min(body.len());
                    continue;
                }
                _ => {}
            }
            pos = sc + 4;
        }
        result
    }

    fn picture(&mut self, b: &mut Bits, out: &mut Vec<Picture>) -> Res<()> {
        let vol = self.vol.clone().ok_or("MPEG-4 picture before its stream header")?;
        if vol.data_partitioned {
            return Err("MPEG-4 video with data partitioning is not supported".into());
        }
        let vop = Vop::parse(b, &vol, self.divx_413)?;
        let res = u64::from(vol.time_resolution);
        // Times: a B picture counts its seconds from the reference before the latest one.
        let time = if vop.kind == VopType::B {
            ((self.last_time_base + u64::from(vop.modulo)) * res + u64::from(vop.increment)) as i64
        } else {
            self.last_time_base = self.time_base;
            self.time_base += u64::from(vop.modulo);
            (self.time_base * res + u64::from(vop.increment)) as i64
        };
        if !vop.coded {
            if vop.kind != VopType::B && !self.packed
                && let Some(f) = self.future.clone()
            {
                // A picture the encoder left out: the previous one again.
                if let Some(h) = self.held.replace(f) {
                    out.push(h);
                }
            }
            return Ok(());
        }
        let (mbw, mbh) = mb_size(&vol);
        self.intra = vec![IntraBlock::default(); mbw * mbh * 6];
        self.mvs = vec![MvBlock::default(); mbw * mbh * 4];
        self.info = vec![MbInfo::default(); mbw * mbh];
        match vop.kind {
            VopType::B => {
                let (Some(past), Some(future)) = (&self.past, &self.future) else { return Ok(()) };
                if self.future_info.len() != mbw * mbh {
                    return Ok(());
                }
                let trd = (self.future_time - self.past_time).max(1) as i32;
                let trb = (time - self.past_time).clamp(0, i64::from(trd)) as i32;
                let mut pic = Picture::new(&vol);
                let ctx = Ctx { vol: &vol, vop: &vop, mbw, mbh };
                let r = decode_b(b, &ctx, (past, future), &self.future_info, (trb, trd), self.dct_type_always, &mut pic);
                out.push(pic);
                r
            }
            _ => {
                if vop.kind != VopType::I && self.future.is_none() {
                    return Ok(()); // no reference yet (stream joined mid-way)
                }
                let mut pic = Picture::new(&vol);
                let ctx = Ctx { vol: &vol, vop: &vop, mbw, mbh };
                let start = b.clone();
                let mut r = self.decode_ip(b, &ctx, &mut pic);
                if r.is_err() && vol.interlaced && vop.kind != VopType::I {
                    // Try the other reading of the field DCT flag (see `dct_type_always`).
                    self.dct_type_always = !self.dct_type_always;
                    let mut again = start.clone();
                    let mut pic2 = Picture::new(&vol);
                    self.intra = vec![IntraBlock::default(); mbw * mbh * 6];
                    self.mvs = vec![MvBlock::default(); mbw * mbh * 4];
                    self.info = vec![MbInfo::default(); mbw * mbh];
                    let r2 = self.decode_ip(&mut again, &ctx, &mut pic2);
                    if r2.is_ok() {
                        (r, pic, *b) = (r2, pic2, again);
                    } else {
                        self.dct_type_always = !self.dct_type_always;
                    }
                }
                self.past = self.future.take();
                self.past_time = self.future_time;
                self.future = Some(pic.clone());
                self.future_time = time;
                self.future_info = std::mem::take(&mut self.info);
                if let Some(h) = self.held.replace(pic) {
                    out.push(h);
                }
                r
            }
        }
    }

    /// An I, P or S picture.
    fn decode_ip(&mut self, b: &mut Bits, ctx: &Ctx, pic: &mut Picture) -> Res<()> {
        // The reference is lent out while this picture is decoded.
        let reference = self.future.take();
        let r = self.decode_ip_from(b, ctx, pic, if ctx.vop.kind == VopType::I { None } else { reference.as_ref() });
        self.future = reference;
        r
    }

    fn decode_ip_from(&mut self, b: &mut Bits, ctx: &Ctx, pic: &mut Picture, reference: Option<&Picture>) -> Res<()> {
        let (vol, vop) = (ctx.vol, ctx.vop);
        let mbs = ctx.mbw * ctx.mbh;
        let mut qp = vop.quant as i32;
        let mut packet = 1u32;
        let mut running_qp: Option<i32> = None;
        let gmc = (vop.kind == VopType::S).then(|| gmc_vector(vol, vop));
        let mut mb = 0;
        while mb < mbs {
            if b.overrun {
                return Err("MPEG-4 picture data ends early".into());
            }
            if mb > 0 && !vol.resync_disabled && let Some(h) = resync(b, ctx, mbs)? {
                mb = h.mb.min(mbs - 1);
                qp = h.quant;
                packet += 1;
                running_qp = None;
            }
            let (mx, my) = (mb % ctx.mbw, mb / ctx.mbw);
            // Macroblock header.
            let kind;
            let cbpc;
            let mut mcsel = false;
            if vop.kind == VopType::I {
                let v = read_vlc(b, tables::mcbpc_intra(), true)?;
                kind = if v / 4 == 1 { 4 } else { 3 };
                cbpc = (v % 4) as u32;
            } else {
                if b.bit() {
                    // Not coded: a copy of the reference (moved by the global motion in an S picture).
                    let mv = gmc.map_or([0, 0], |g| g.mb_vector(mx, my));
                    let r = reference.ok_or("no reference picture")?;
                    match gmc {
                        Some(g) => predict_gmc(r, pic, mx, my, &g, vop.rounding as i32),
                        None => predict_mb(vol, r, pic, mx, my, &[[0, 0]; 4], false, vop.rounding as i32),
                    }
                    self.info[mb] = MbInfo { kind: MbKind::Skipped, mv: [mv; 4] };
                    self.set_mvs(ctx, mx, my, [mv; 4], packet);
                    mb += 1;
                    continue;
                }
                let v = read_vlc(b, tables::mcbpc_inter(), true)?;
                kind = (v / 4) as i32;
                cbpc = (v % 4) as u32;
                if gmc.is_some() && kind < 2 {
                    mcsel = b.bit();
                }
            }
            let intra = kind >= 3;
            let ac_pred = intra && b.bit();
            let mut cbpy = read_vlc(b, tables::cbpy(), false)? as u32;
            if !intra {
                cbpy ^= 15;
            }
            if kind == 1 || kind == 4 {
                qp = (qp + [-1, -2, 1, 2][b.read(2) as usize]).clamp(1, 31);
            }
            let cbp = (cbpy << 2) | cbpc;
            // Interlaced coding: field DCT, and field motion for an inter macroblock.
            let mut field_dct = false;
            let mut field_pred: Option<[usize; 2]> = None;
            if vol.interlaced {
                if intra || cbp != 0 || self.dct_type_always {
                    field_dct = b.bit();
                }
                if !intra && !mcsel && kind < 2 && b.bit() {
                    field_pred = Some([b.read(1) as usize, b.read(1) as usize]);
                }
            }
            if intra {
                let rq = running_qp.unwrap_or(qp);
                let dc_vlc = use_dc_vlc(vop.intra_dc_thr, rq);
                self.info[mb] = MbInfo { kind: MbKind::Intra, mv: [[0, 0]; 4] };
                self.set_mvs(ctx, mx, my, [[0, 0]; 4], packet);
                for blk in 0..6 {
                    let coded = cbp & (32 >> blk) != 0;
                    self.intra_block(b, ctx, pic, (mx, my, blk), qp, coded, ac_pred, dc_vlc, packet, field_dct)?;
                }
            } else {
                let mut mvs = [[0i32; 2]; 4];
                if mcsel {
                    let g = gmc.as_ref().ok_or("no global motion")?;
                    mvs = [g.mb_vector(mx, my); 4];
                    predict_gmc(reference.ok_or("no reference picture")?, pic, mx, my, g, vop.rounding as i32);
                } else if let Some(sel) = field_pred {
                    // Two field vectors; the vertical predictor is in field units.
                    let pred = self.predict_mv(ctx, mx, my, 0, packet);
                    let mut fm = [[0i32; 2]; 2];
                    for v in &mut fm {
                        let dx = read_mvd(b, vop.fcode_f)?;
                        let dy = read_mvd(b, vop.fcode_f)?;
                        *v = [wrap(pred[0] + dx, vop.fcode_f), wrap(pred[1] / 2 + dy, vop.fcode_f)];
                    }
                    predict_fields(vol, reference.ok_or("no reference picture")?, pic, mx, my, fm, sel, vop.rounding as i32);
                    let (sx, sy) = (fm[0][0] + fm[1][0], fm[0][1] + fm[1][1]);
                    mvs = [[(sx >> 1) | (sx & 1), sy]; 4];
                } else {
                    let four = kind == 2;
                    for k in 0..if four { 4 } else { 1 } {
                        let pred = self.predict_mv(ctx, mx, my, k, packet);
                        let dx = read_mvd(b, vop.fcode_f)?;
                        let dy = read_mvd(b, vop.fcode_f)?;
                        let mv = [wrap(pred[0] + dx, vop.fcode_f), wrap(pred[1] + dy, vop.fcode_f)];
                        if four {
                            mvs[k] = mv;
                            // later blocks of this macroblock predict from this one
                            self.mvs[luma_index(ctx, mx, my, k)] = MvBlock { packet, mv };
                        } else {
                            mvs = [mv; 4];
                        }
                    }
                    predict_mb(vol, reference.ok_or("no reference picture")?, pic, mx, my, &mvs, kind == 2, vop.rounding as i32);
                }
                self.info[mb] = MbInfo { kind: if kind == 2 { MbKind::Inter4v } else { MbKind::Inter }, mv: mvs };
                self.set_mvs(ctx, mx, my, mvs, packet);
                for blk in 0..6 {
                    if cbp & (32 >> blk) != 0 {
                        inter_block(b, ctx, pic, (mx, my, blk), qp, field_dct)?;
                    }
                }
            }
            running_qp = Some(qp);
            mb += 1;
        }
        Ok(())
    }

    fn set_mvs(&mut self, ctx: &Ctx, mx: usize, my: usize, mvs: [[i32; 2]; 4], packet: u32) {
        for (k, mv) in mvs.into_iter().enumerate() {
            self.mvs[luma_index(ctx, mx, my, k)] = MvBlock { packet, mv };
        }
    }

    /// The median vector predictor of luma block `k` of macroblock (mx, my) (§7.6.5).
    fn predict_mv(&self, ctx: &Ctx, mx: usize, my: usize, k: usize, packet: u32) -> [i32; 2] {
        let (bx, by) = (mx as isize * 2 + (k & 1) as isize, my as isize * 2 + (k >> 1) as isize);
        let w = ctx.mbw as isize * 2;
        let h = ctx.mbh as isize * 2;
        let get = |x: isize, y: isize| -> Option<[i32; 2]> {
            if x < 0 || y < 0 || x >= w || y >= h {
                return None;
            }
            let m = self.mvs[(y * w + x) as usize];
            (m.packet == packet).then_some(m.mv)
        };
        // Left, above, and above-right: the next macroblock's block for the top blocks, this
        // macroblock's own blocks for the bottom ones (block 3: its top-left block).
        let a = get(bx - 1, by);
        let b = get(bx, by - 1);
        let c = get(bx + [2, 1, 1, -1][k], by - 1);
        let cands = [a, b, c];
        let valid = cands.iter().filter(|c| c.is_some()).count();
        match valid {
            0 => [0, 0],
            1 => cands.iter().flatten().next().copied().unwrap_or([0, 0]),
            _ => {
                let v: Vec<[i32; 2]> = cands.iter().map(|c| c.unwrap_or([0, 0])).collect();
                [median(v[0][0], v[1][0], v[2][0]), median(v[0][1], v[1][1], v[2][1])]
            }
        }
    }

    #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
    fn intra_block(
        &mut self,
        b: &mut Bits,
        ctx: &Ctx,
        pic: &mut Picture,
        (mx, my, blk): (usize, usize, usize),
        qp: i32,
        coded: bool,
        ac_pred: bool,
        dc_vlc: bool,
        packet: u32,
        field_dct: bool,
    ) -> Res<()> {
        let vol = ctx.vol;
        let luma = blk < 4;
        let scaler = dc_scaler(qp, luma);
        // Neighbours: left (A), above-left (B), above (C).
        let (gx, gy, gw) = block_pos(ctx, mx, my, blk);
        let base = block_base(ctx, blk);
        let get = |x: isize, y: isize| -> Option<IntraBlock> {
            if x < 0 || y < 0 {
                return None;
            }
            let e = self.intra[base + y as usize * gw + x as usize];
            (e.packet == packet).then_some(e)
        };
        let (a, bb, c) = (get(gx - 1, gy), get(gx - 1, gy - 1), get(gx, gy - 1));
        let fa = a.map_or(1024, |e| e.dc);
        let fb = bb.map_or(1024, |e| e.dc);
        let fc = c.map_or(1024, |e| e.dc);
        let from_above = (fa - fb).abs() < (fb - fc).abs();
        let pred_dc = if from_above { fc } else { fa };
        let scan: &[u8; 64] = if ac_pred {
            if from_above { &tables::ALT_HORIZONTAL } else { &tables::ALT_VERTICAL }
        } else if ctx.vop.alternate_scan {
            &tables::ALT_VERTICAL
        } else {
            &tables::ZIGZAG
        };
        let mut qf = [0i32; 64];
        let mut start = 0;
        if dc_vlc {
            let size = read_vlc(b, tables::dc_size(luma), false)? as u32;
            let diff = if size == 0 {
                0
            } else {
                let code = b.read(size) as i32;
                if size > 8 {
                    b.skip(1);
                }
                if code >> (size - 1) == 0 { code - (1 << size) + 1 } else { code }
            };
            qf[0] = diff;
            start = 1;
        }
        if coded {
            read_coefficients(b, tables::intra(), scan, start, &mut qf)?;
        }
        // DC: predicted, then scaled.
        let dc_q = qf[0] + div_round(pred_dc, scaler);
        qf[0] = dc_q;
        // AC prediction of the first row or column.
        if ac_pred {
            if from_above {
                if let Some(c) = c {
                    for i in 1..8 {
                        qf[i] += div_round(c.row[i - 1] * c.qp, qp);
                    }
                }
            } else if let Some(a) = a {
                for i in 1..8 {
                    qf[i * 8] += div_round(a.col[i - 1] * a.qp, qp);
                }
            }
        }
        let mut f = [0i32; 64];
        f[0] = (dc_q * scaler).clamp(-2048, 2047);
        let mut e = IntraBlock { packet, dc: f[0], qp, ..Default::default() };
        for i in 1..8 {
            e.row[i - 1] = qf[i];
            e.col[i - 1] = qf[i * 8];
        }
        self.intra[base + gy as usize * gw + gx as usize] = e;
        dequant(vol, &qf, &mut f, qp, true);
        mc::idct(&mut f);
        put_block(pic.plane_mut(blk), mx, my, blk, &f, field_dct);
        Ok(())
    }
}

struct Ctx<'a> {
    vol: &'a Vol,
    vop: &'a Vop,
    mbw: usize,
    mbh: usize,
}

fn luma_index(ctx: &Ctx, mx: usize, my: usize, k: usize) -> usize {
    (my * 2 + (k >> 1)) * ctx.mbw * 2 + mx * 2 + (k & 1)
}

/// Grid position and width of block `blk` among the blocks of its plane.
fn block_pos(ctx: &Ctx, mx: usize, my: usize, blk: usize) -> (isize, isize, usize) {
    if blk < 4 {
        ((mx * 2 + (blk & 1)) as isize, (my * 2 + (blk >> 1)) as isize, ctx.mbw * 2)
    } else {
        (mx as isize, my as isize, ctx.mbw)
    }
}

/// Where a plane's blocks start in the intra prediction store.
fn block_base(ctx: &Ctx, blk: usize) -> usize {
    let luma = ctx.mbw * ctx.mbh * 4;
    match blk {
        0..=3 => 0,
        4 => luma,
        _ => luma + ctx.mbw * ctx.mbh,
    }
}

fn median(a: i32, b: i32, c: i32) -> i32 {
    a.max(b).min(a.min(b).max(c))
}

/// Integer division rounded to the nearest, halves away from zero (the standard's `//`).
fn div_round(a: i32, b: i32) -> i32 {
    if b == 0 {
        return 0;
    }
    if (a >= 0) == (b > 0) { (a + b / 2) / b } else { (a - b / 2) / b }
}

fn dc_scaler(qp: i32, luma: bool) -> i32 {
    match (luma, qp) {
        (_, ..=4) => 8,
        (true, 5..=8) => 2 * qp,
        (true, 9..=24) => qp + 8,
        (true, _) => 2 * qp - 16,
        (false, 5..=24) => (qp + 13) / 2,
        (false, _) => qp - 6,
    }
}

fn use_dc_vlc(thr: u32, qp: i32) -> bool {
    match thr {
        0 => true,
        7.. => false,
        t => qp < 11 + 2 * t as i32,
    }
}

fn read_vlc(b: &mut Bits, t: &tables::Vlc, stuffing: bool) -> Res<i16> {
    for _ in 0..64 {
        let (v, len) = t.look(b.peek(t.bits));
        if len == 0 {
            return Err("damaged MPEG-4 data (unknown code)".into());
        }
        b.skip(u32::from(len));
        if v == -1 && stuffing {
            continue;
        }
        return Ok(v);
    }
    Err("damaged MPEG-4 data (endless stuffing)".into())
}

/// TCOEF events into `qf` (raster order) through `scan`, from scan position `start`.
fn read_coefficients(b: &mut Bits, t: &tables::Tcoef, scan: &[u8; 64], start: usize, qf: &mut [i32; 64]) -> Res<()> {
    let mut i = start;
    loop {
        let (v, len) = t.vlc.look(b.peek(t.vlc.bits));
        if len == 0 {
            return Err("damaged MPEG-4 block (unknown coefficient code)".into());
        }
        b.skip(u32::from(len));
        let (last, run, level);
        if v >= 0 {
            let e = t.entries[v as usize];
            let neg = b.bit();
            last = e >> 12 != 0;
            run = i32::from((e >> 6) & 63);
            let l = i32::from(e & 63);
            level = if neg { -l } else { l };
        } else if !b.bit() {
            // Escape 1: level beyond LMAX.
            let (v2, l2) = t.vlc.look(b.peek(t.vlc.bits));
            if l2 == 0 || v2 < 0 {
                return Err("damaged MPEG-4 block (escape)".into());
            }
            b.skip(u32::from(l2));
            let e = t.entries[v2 as usize];
            last = e >> 12 != 0;
            run = i32::from((e >> 6) & 63);
            let l = i32::from(e & 63) + t.lmax(last, run as usize);
            level = if b.bit() { -l } else { l };
        } else if !b.bit() {
            // Escape 2: run beyond RMAX.
            let (v2, l2) = t.vlc.look(b.peek(t.vlc.bits));
            if l2 == 0 || v2 < 0 {
                return Err("damaged MPEG-4 block (escape)".into());
            }
            b.skip(u32::from(l2));
            let e = t.entries[v2 as usize];
            last = e >> 12 != 0;
            let l = i32::from(e & 63);
            run = i32::from((e >> 6) & 63) + t.rmax(last, l) + 1;
            level = if b.bit() { -l } else { l };
        } else {
            // Escape 3: fixed length.
            last = b.bit();
            run = b.read(6) as i32;
            b.skip(1);
            let raw = b.read(12) as i32;
            b.skip(1);
            level = if raw & 0x800 != 0 { raw - 4096 } else { raw };
        }
        i += run as usize;
        if i >= 64 {
            return Err("damaged MPEG-4 block (too many coefficients)".into());
        }
        qf[scan[i] as usize] = level;
        i += 1;
        if last {
            return Ok(());
        }
        if b.overrun {
            return Err("MPEG-4 block data ends early".into());
        }
    }
}

/// Inverse quantisation of `qf` into `f` (an intra block's DC is already in `f[0]`).
fn dequant(vol: &Vol, qf: &[i32; 64], f: &mut [i32; 64], qp: i32, intra: bool) {
    let first = usize::from(intra);
    if vol.mpeg_quant {
        let w = if intra { &vol.intra_matrix } else { &vol.inter_matrix };
        let mut sum = if intra { f[0] } else { 0 };
        for i in first..64 {
            let q = qf[i];
            let v = if q == 0 {
                0
            } else if intra {
                (2 * q * i32::from(w[i]) * qp) / 16
            } else {
                ((2 * q + q.signum()) * i32::from(w[i]) * qp) / 16
            };
            f[i] = v.clamp(-2048, 2047);
            sum += f[i];
        }
        // Mismatch control.
        if sum & 1 == 0 {
            f[63] += if f[63] & 1 != 0 { -1 } else { 1 };
        }
    } else {
        let odd = if qp & 1 == 1 { 0 } else { 1 };
        for i in first..64 {
            let q = qf[i];
            f[i] = if q == 0 {
                0
            } else {
                let m = qp * (2 * q.abs() + 1) - odd;
                (if q < 0 { -m } else { m }).clamp(-2048, 2047)
            };
        }
    }
}

/// Write an IDCT block: an intra block as is, an inter block added to the prediction already there.
fn put_block(p: &mut Plane, mx: usize, my: usize, blk: usize, f: &[i32; 64], field_dct: bool) {
    let (x0, y0, step) = block_origin(mx, my, blk, field_dct);
    for j in 0..8 {
        let row = &mut p.data[(y0 + j * step) * p.stride + x0..][..8];
        for (i, px) in row.iter_mut().enumerate() {
            *px = f[j * 8 + i].clamp(0, 255) as u8;
        }
    }
}

fn add_block(p: &mut Plane, mx: usize, my: usize, blk: usize, f: &[i32; 64], field_dct: bool) {
    let (x0, y0, step) = block_origin(mx, my, blk, field_dct);
    for j in 0..8 {
        let row = &mut p.data[(y0 + j * step) * p.stride + x0..][..8];
        for (i, px) in row.iter_mut().enumerate() {
            *px = (i32::from(*px) + f[j * 8 + i]).clamp(0, 255) as u8;
        }
    }
}

/// Top-left sample of a block and its row step: with field DCT the luma blocks hold the rows of
/// one field (blocks 0 and 1 the top field, 2 and 3 the bottom one).
fn block_origin(mx: usize, my: usize, blk: usize, field_dct: bool) -> (usize, usize, usize) {
    match (blk, field_dct) {
        (0..=3, false) => (mx * 16 + (blk & 1) * 8, my * 16 + (blk >> 1) * 8, 1),
        (0..=3, true) => (mx * 16 + (blk & 1) * 8, my * 16 + (blk >> 1), 2),
        _ => (mx * 8, my * 8, 1),
    }
}

fn inter_block(b: &mut Bits, ctx: &Ctx, pic: &mut Picture, (mx, my, blk): (usize, usize, usize), qp: i32, field_dct: bool) -> Res<()> {
    let mut qf = [0i32; 64];
    let scan = if ctx.vop.alternate_scan { &tables::ALT_VERTICAL } else { &tables::ZIGZAG };
    read_coefficients(b, tables::inter(), scan, 0, &mut qf)?;
    let mut f = [0i32; 64];
    dequant(ctx.vol, &qf, &mut f, qp, false);
    mc::idct(&mut f);
    add_block(pic.plane_mut(blk), mx, my, blk, &f, field_dct);
    Ok(())
}

/// One motion vector difference component (§6.3.6.2).
fn read_mvd(b: &mut Bits, fcode: u32) -> Res<i32> {
    let code = i32::from(read_vlc(b, tables::mvd(), false)?);
    if code == 0 {
        return Ok(0);
    }
    let neg = b.bit();
    let r = fcode - 1;
    let d = if r > 0 { ((code - 1) << r) + b.read(r) as i32 + 1 } else { code };
    Ok(if neg { -d } else { d })
}

/// A vector back into the range its `fcode` allows.
fn wrap(v: i32, fcode: u32) -> i32 {
    let f = 1 << (fcode - 1);
    let (low, high, range) = (-32 * f, 32 * f - 1, 64 * f);
    if v < low {
        v + range
    } else if v > high {
        v - range
    } else {
        v
    }
}

struct Resync {
    mb: usize,
    quant: i32,
}

/// A video packet header at this point, if there is one (§6.2.5.2).
fn resync(b: &mut Bits, ctx: &Ctx, mbs: usize) -> Res<Option<Resync>> {
    let vop = ctx.vop;
    let n = match b.to_align() {
        0 => 8,
        n => n,
    };
    let stuffing = (1u32 << (n - 1)) - 1;
    let len = match vop.kind {
        VopType::I => 17,
        VopType::B => 16 + vop.fcode_f.max(vop.fcode_b),
        _ => 16 + vop.fcode_f,
    };
    if n + len > 32 || b.peek(n) != stuffing || b.peek(n + len) != ((stuffing << len) | 1) {
        return Ok(None);
    }
    b.skip(n + len);
    let mb_bits = (32 - (mbs as u32 - 1).max(1).leading_zeros()).max(1);
    let mb = b.read(mb_bits) as usize;
    let quant = b.read(ctx.vol.quant_bits).max(1) as i32;
    if b.bit() {
        // header_extension_code: time and picture type again.
        while b.bit() {
            if b.overrun {
                return Err("damaged MPEG-4 packet header".into());
            }
        }
        b.skip(1);
        b.skip(ctx.vol.time_bits);
        b.skip(1);
        b.skip(2); // vop_coding_type
        b.skip(3); // intra_dc_vlc_thr
        if vop.kind == VopType::S && ctx.vol.sprite == 2 {
            for _ in 0..ctx.vol.warp_points {
                headers::skip_trajectory(b);
                b.skip(1);
                headers::skip_trajectory(b);
                b.skip(1);
            }
        }
        if vop.kind != VopType::I {
            b.skip(3);
        }
        if vop.kind == VopType::B {
            b.skip(3);
        }
    }
    Ok(Some(Resync { mb, quant }))
}

/// Luma prediction of a macroblock (1 or 4 vectors) and its chroma, written into `pic`.
#[allow(clippy::too_many_arguments)]
fn predict_mb(vol: &Vol, r: &Picture, pic: &mut Picture, mx: usize, my: usize, mvs: &[[i32; 2]; 4], four: bool, rc: i32) {
    let mut buf = [0u8; 256];
    if four {
        for (k, mv) in mvs.iter().enumerate() {
            let (x, y) = (mx * 16 + (k & 1) * 8, my * 16 + (k >> 1) * 8);
            luma_pred(vol, &r.y, x, y, *mv, 8, rc, &mut buf[..64]);
            store(&mut pic.y, x, y, 8, &buf[..64]);
        }
    } else {
        luma_pred(vol, &r.y, mx * 16, my * 16, mvs[0], 16, rc, &mut buf);
        store(&mut pic.y, mx * 16, my * 16, 16, &buf);
    }
    let c = chroma_vector(vol, mvs, four);
    for (src, dst) in [(&r.u, &mut pic.u), (&r.v, &mut pic.v)] {
        mc::predict_half(src, mc::Area::square(mx * 8, my * 8, 8), c[0], c[1], rc, &mut buf[..64]);
        store(dst, mx * 8, my * 8, 8, &buf[..64]);
    }
}

#[allow(clippy::too_many_arguments)]
fn luma_pred(vol: &Vol, src: &Plane, x: usize, y: usize, mv: [i32; 2], n: usize, rc: i32, out: &mut [u8]) {
    if vol.quarter_sample {
        mc::predict_quarter(src, mc::Area::square(x, y, n), mv[0], mv[1], rc, out);
    } else {
        mc::predict_half(src, mc::Area::square(x, y, n), mv[0], mv[1], rc, out);
    }
}

/// Field prediction of a macroblock: each field (top = even rows) from the chosen field of the
/// reference, with its own vector (vertical in field units).
#[allow(clippy::too_many_arguments)]
fn predict_fields(vol: &Vol, r: &Picture, pic: &mut Picture, mx: usize, my: usize, mvs: [[i32; 2]; 2], sel: [usize; 2], rc: i32) {
    let mut buf = [0u8; 128];
    for i in 0..2 {
        let a = mc::Area { x: mx * 16, y: my * 8, w: 16, h: 8, field: Some(sel[i]) };
        if vol.quarter_sample {
            mc::predict_quarter(&r.y, a, mvs[i][0], mvs[i][1], rc, &mut buf);
        } else {
            mc::predict_half(&r.y, a, mvs[i][0], mvs[i][1], rc, &mut buf);
        }
        store_field(&mut pic.y, mx * 16, my * 16 + i, 16, 8, &buf);
        let c = chroma_vector(vol, &[mvs[i]; 4], false);
        let ca = mc::Area { x: mx * 8, y: my * 4, w: 8, h: 4, field: Some(sel[i]) };
        for (src, dst) in [(&r.u, &mut pic.u), (&r.v, &mut pic.v)] {
            mc::predict_half(src, ca, c[0], c[1], rc, &mut buf[..32]);
            store_field(dst, mx * 8, my * 8 + i, 8, 4, &buf[..32]);
        }
    }
}

/// A `w × h` block into every other row from row `y`.
fn store_field(p: &mut Plane, x: usize, y: usize, w: usize, h: usize, buf: &[u8]) {
    for j in 0..h {
        p.data[(y + 2 * j) * p.stride + x..][..w].copy_from_slice(&buf[j * w..j * w + w]);
    }
}

fn store(p: &mut Plane, x: usize, y: usize, n: usize, buf: &[u8]) {
    for j in 0..n {
        p.data[(y + j) * p.stride + x..][..n].copy_from_slice(&buf[j * n..j * n + n]);
    }
}

/// The chroma vector (half samples of the chroma plane) for a macroblock's luma vectors.
fn chroma_vector(vol: &Vol, mvs: &[[i32; 2]; 4], four: bool) -> [i32; 2] {
    // Luma vectors in half samples (a quarter-sample vector halved, towards zero).
    let half = |v: i32| if vol.quarter_sample { v / 2 } else { v };
    let mut out = [0; 2];
    for (c, o) in out.iter_mut().enumerate() {
        if four {
            let s: i32 = mvs.iter().map(|m| half(m[c])).sum();
            const TAB: [i32; 16] = [0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2];
            let a = s.abs();
            let v = (a >> 4) * 2 + TAB[(a & 15) as usize];
            *o = if s < 0 { -v } else { v };
        } else {
            let v = half(mvs[0][c]);
            *o = (v >> 1) | (v & 1);
        }
    }
    out
}

/// Global motion of an S picture: up to three warping points give a translation, a similarity
/// (turn and zoom) or an affine warp of the reference. Evaluated per sample with bilinear
/// interpolation at the stream's precision; close to, not bit-exact with, the standard's fixed-point
/// warp.
#[derive(Clone, Copy)]
struct Gmc {
    /// Source position of luma sample (x, y): `u = a0 + a1·x + a2·y`, `v = b0 + b1·x + b2·y` (samples).
    a: [f64; 3],
    b: [f64; 3],
    /// Vector units per sample (2 or 4).
    unit: f64,
}

impl Gmc {
    /// The macroblock's mean global motion as a vector (half or quarter samples), which other
    /// vectors are predicted from.
    fn mb_vector(&self, mx: usize, my: usize) -> [i32; 2] {
        let (cx, cy) = (mx as f64 * 16.0 + 7.5, my as f64 * 16.0 + 7.5);
        [
            ((self.a[0] + self.a[1] * cx + self.a[2] * cy - cx) * self.unit).round() as i32,
            ((self.b[0] + self.b[1] * cx + self.b[2] * cy - cy) * self.unit).round() as i32,
        ]
    }
}

fn gmc_vector(vol: &Vol, vop: &Vop) -> Gmc {
    let s = f64::from(2u32 << vol.warp_accuracy);
    let pts = vol.warp_points.min(3) as usize;
    let d = |i: usize| (f64::from(vop.warp[i].0) / s, f64::from(vop.warp[i].1) / s);
    let (w, h) = (f64::from(vol.width), f64::from(vol.height));
    let (du0, dv0) = if pts >= 1 { d(0) } else { (0.0, 0.0) };
    let (mut a, mut b) = ([du0, 1.0, 0.0], [dv0, 0.0, 1.0]);
    // The points after the first are sent as differences from it.
    if pts >= 2 {
        // Point 1 sits at the top-right corner: a turn and zoom.
        let (ex, ey) = (d(1).0 / w, d(1).1 / w);
        a = [du0, 1.0 + ex, -ey];
        b = [dv0, ey, 1.0 + ex];
    }
    if pts >= 3 {
        // Point 2 at the bottom-left corner: a general affine warp.
        a[2] = d(2).0 / h;
        b[2] = 1.0 + d(2).1 / h;
    }
    Gmc { a, b, unit: if vol.quarter_sample { 4.0 } else { 2.0 } }
}

fn predict_gmc(r: &Picture, pic: &mut Picture, mx: usize, my: usize, g: &Gmc, _rc: i32) {
    // Luma, then chroma (half the size: the same warp on half coordinates).
    for (src, dst, n, scale) in [(&r.y, &mut pic.y, 16usize, 1.0f64), (&r.u, &mut pic.u, 8, 0.5), (&r.v, &mut pic.v, 8, 0.5)] {
        let (x0, y0) = (mx * n, my * n);
        let (w, h) = (src.w as isize, src.h as isize);
        let at = |x: isize, y: isize| f64::from(src.data[y.clamp(0, h - 1) as usize * src.stride + x.clamp(0, w - 1) as usize]);
        for j in 0..n {
            for i in 0..n {
                // Luma coordinates of this sample, warped, back to this plane.
                let (lx, ly) = ((x0 + i) as f64 / scale, (y0 + j) as f64 / scale);
                let u = (g.a[0] + g.a[1] * lx + g.a[2] * ly) * scale;
                let v = (g.b[0] + g.b[1] * lx + g.b[2] * ly) * scale;
                let (fx, fy) = (u.floor(), v.floor());
                let (tx, ty) = (u - fx, v - fy);
                let (ix, iy) = (fx as isize, fy as isize);
                let val = (1.0 - ty) * ((1.0 - tx) * at(ix, iy) + tx * at(ix + 1, iy))
                    + ty * ((1.0 - tx) * at(ix, iy + 1) + tx * at(ix + 1, iy + 1));
                dst.data[(y0 + j) * dst.stride + x0 + i] = val.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// A B picture (§7.6.9): forward, backward, interpolated or direct prediction per macroblock.
#[allow(clippy::too_many_arguments)]
fn decode_b(
    b: &mut Bits,
    ctx: &Ctx,
    (past, future): (&Picture, &Picture),
    future_info: &[MbInfo],
    (trb, trd): (i32, i32),
    dct_type_always: bool,
    pic: &mut Picture,
) -> Res<()> {
    let (vol, vop) = (ctx.vol, ctx.vop);
    let mbs = ctx.mbw * ctx.mbh;
    let mut qp = vop.quant as i32;
    // Vector predictors per field (a frame vector sets both); vertical in frame units.
    let (mut pf, mut pb) = ([[0i32; 2]; 2], [[0i32; 2]; 2]);
    let mut fwd = Picture::new(vol);
    let mut bwd = Picture::new(vol);
    let mut mb = 0;
    while mb < mbs {
        if b.overrun {
            return Err("MPEG-4 picture data ends early".into());
        }
        if mb > 0 && !vol.resync_disabled && let Some(h) = resync(b, ctx, mbs)? {
            mb = h.mb.min(mbs - 1);
            qp = h.quant;
            pf = [[0, 0]; 2];
            pb = [[0, 0]; 2];
        }
        let (mx, my) = (mb % ctx.mbw, mb / ctx.mbw);
        if mx == 0 {
            pf = [[0, 0]; 2];
            pb = [[0, 0]; 2];
        }
        let co = future_info[mb];
        if co.kind == MbKind::Skipped {
            // Skipped in the reference after it: a plain copy of the reference before.
            predict_mb(vol, past, pic, mx, my, &[[0, 0]; 4], false, 0);
            mb += 1;
            continue;
        }
        // modb, mb_type, cbpb. modb "1": direct, with no vector difference and no coefficients.
        let short = b.peek(1) == 1;
        let (mode, cbp) = if b.bit() {
            (0, 0)
        } else {
            let with_cbp = !b.bit();
            let mut mode = 0;
            while !b.bit() {
                mode += 1;
                if mode > 3 {
                    return Err("damaged MPEG-4 B macroblock".into());
                }
            }
            let cbp = if with_cbp { b.read(6) } else { 0 };
            (mode, cbp)
        };
        // mode: 0 direct, 1 interpolated, 2 backward, 3 forward
        if mode != 0 && cbp != 0 && b.bit() {
            qp = (qp + if b.bit() { 2 } else { -2 }).clamp(1, 31);
        }
        let mut field_dct = false;
        let mut fields: Option<([usize; 2], [usize; 2])> = None;
        if vol.interlaced {
            if cbp != 0 || dct_type_always {
                field_dct = b.bit();
            }
            if mode != 0 && b.bit() {
                let mut f = [0, 0];
                let mut bk = [0, 0];
                if mode != 2 {
                    f = [b.read(1) as usize, b.read(1) as usize];
                }
                if mode != 3 {
                    bk = [b.read(1) as usize, b.read(1) as usize];
                }
                fields = Some((f, bk));
            }
        }
        // One direction's motion: a frame vector, or two field vectors with their reference fields.
        let mut read = |pred: &mut [[i32; 2]; 2], fcode: u32, sel: Option<[usize; 2]>| -> Res<Motion> {
            match sel {
                None => {
                    let x = wrap(pred[0][0] + read_mvd(b, fcode)?, fcode);
                    let y = wrap(pred[0][1] + read_mvd(b, fcode)?, fcode);
                    *pred = [[x, y]; 2];
                    Ok(Motion::Frame([x, y]))
                }
                Some(sel) => {
                    let mut mv = [[0i32; 2]; 2];
                    for i in 0..2 {
                        let x = wrap(pred[i][0] + read_mvd(b, fcode)?, fcode);
                        let y = wrap(pred[i][1] / 2 + read_mvd(b, fcode)?, fcode);
                        pred[i] = [x, y * 2];
                        mv[i] = [x, y];
                    }
                    Ok(Motion::Field(mv, sel))
                }
            }
        };
        let fsel = fields.map(|f| f.0);
        let bsel = fields.map(|f| f.1);
        let (fwd_m, bwd_m) = match mode {
            0 => {
                let (dx, dy) = if short { (0, 0) } else { (read_mvd(b, 1)?, read_mvd(b, 1)?) };
                let mut f4 = [[0i32; 2]; 4];
                let mut b4 = [[0i32; 2]; 4];
                for k in 0..4 {
                    let mv = match co.kind {
                        MbKind::Intra => [0, 0],
                        MbKind::Inter4v => co.mv[k],
                        _ => co.mv[0],
                    };
                    for c in 0..2 {
                        let d = [dx, dy][c];
                        f4[k][c] = trb * mv[c] / trd + d;
                        b4[k][c] = if d == 0 { (trb - trd) * mv[c] / trd } else { f4[k][c] - mv[c] };
                    }
                }
                (Some(Motion::Four(f4)), Some(Motion::Four(b4)))
            }
            1 => {
                let f = read(&mut pf, vop.fcode_f, fsel)?;
                let bb = read(&mut pb, vop.fcode_b, bsel)?;
                (Some(f), Some(bb))
            }
            2 => (None, Some(read(&mut pb, vop.fcode_b, bsel)?)),
            _ => (Some(read(&mut pf, vop.fcode_f, fsel)?), None),
        };
        match (fwd_m, bwd_m) {
            (Some(f), Some(bm)) => {
                f.predict(vol, past, &mut fwd, mx, my);
                bm.predict(vol, future, &mut bwd, mx, my);
                average(pic, &fwd, &bwd, mx, my);
            }
            (Some(f), None) => f.predict(vol, past, pic, mx, my),
            (None, Some(bm)) => bm.predict(vol, future, pic, mx, my),
            (None, None) => {}
        }
        for blk in 0..6 {
            if cbp & (32 >> blk) != 0 {
                inter_block(b, ctx, pic, (mx, my, blk), qp, field_dct)?;
            }
        }
        mb += 1;
    }
    Ok(())
}

/// The motion of one prediction direction of a B macroblock.
enum Motion {
    Frame([i32; 2]),
    Four([[i32; 2]; 4]),
    Field([[i32; 2]; 2], [usize; 2]),
}

impl Motion {
    fn predict(&self, vol: &Vol, r: &Picture, pic: &mut Picture, mx: usize, my: usize) {
        match *self {
            Motion::Frame(mv) => predict_mb(vol, r, pic, mx, my, &[mv; 4], false, 0),
            Motion::Four(mvs) => predict_mb(vol, r, pic, mx, my, &mvs, true, 0),
            Motion::Field(mvs, sel) => predict_fields(vol, r, pic, mx, my, mvs, sel, 0),
        }
    }
}

/// The rounded mean of the forward and backward predictions of a macroblock.
fn average(pic: &mut Picture, f: &Picture, bw: &Picture, mx: usize, my: usize) {
    for blk in [0usize, 4, 5] {
        let (n, x0, y0) = if blk == 0 { (16, mx * 16, my * 16) } else { (8, mx * 8, my * 8) };
        let (fp, bp) = (f.plane(blk), bw.plane(blk));
        let stride = fp.stride;
        let dst = pic.plane_mut(blk);
        for j in 0..n {
            let o = (y0 + j) * stride + x0;
            for i in 0..n {
                dst.data[o + i] = ((u16::from(fp.data[o + i]) + u16::from(bp.data[o + i]) + 1) >> 1) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests;
