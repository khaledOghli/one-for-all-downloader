//! Things made out of media rather than converted: pictures, documents, slide
//! shows, text, and videos played backwards.

use crate::convert::{FORMATS, Request, input_arg, probe};
use crate::error::ErrorCode;
use crate::model::{ImageFormat, Output, Play, Progress};
use crate::service::{files_in, stem_of};
use crate::tools::{Tool, Tools};
use crate::{Error, Result, process};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

fn failed(what: &str, err: &str) -> Error {
    crate::convert::ffmpeg_failed(what, err)
}

fn base(tools: &Tools) -> Result<tokio::process::Command> {
    let mut cmd = process::command(&tools.require(Tool::Ffmpeg)?);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-protocol_whitelist", "file,pipe"]);
    Ok(cmd)
}

// ---- pictures -----------------------------------------------------------------

/// Which reader a picture needs, told by its first bytes. The name does not
/// matter, and readers that open other files are never used.
pub fn still_kind(path: &Path) -> Option<&'static str> {
    let mut b = [0u8; 16];
    let n = std::fs::File::open(path).ok()?.read(&mut b).ok()?;
    kind_of_bytes(&b[..n])
}

fn kind_of_bytes(b: &[u8]) -> Option<&'static str> {
    match b {
        [0xff, 0xd8, 0xff, ..] => Some("jpeg_pipe"),
        [0x89, b'P', b'N', b'G', ..] => Some("png_pipe"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp_pipe"),
        [b'B', b'M', _, _, _, _, 0, 0, 0, 0, ..] => Some("bmp_pipe"),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => Some("tiff_pipe"),
        [_, _, _, _, b'f', b't', b'y', b'p', brand @ ..] if [b"heic", b"heix", b"mif1", b"avif"].iter().any(|k| brand.starts_with(*k)) => Some("mov"),
        _ => None,
    }
}

pub async fn size_of(tools: &Tools, path: &Path, kind: &str) -> Result<(u32, u32)> {
    let ffprobe = tools.require(Tool::Ffmpeg)?.with_file_name(format!("ffprobe{}", std::env::consts::EXE_SUFFIX));
    let mut out = Vec::new();
    // Photos from phones are a grid of tiles; the grid has the real size. Older
    // versions do not know about grids.
    for groups in [true, false] {
        let mut cmd = process::command(&ffprobe);
        cmd.args(["-v", "error", "-protocol_whitelist", "file,pipe", "-f", kind, "-show_streams"]);
        if groups {
            cmd.arg("-show_stream_groups");
        }
        cmd.args(["-of", "json", "-i"]).arg(input_arg(path));
        let (ok, found, _) = process::capture(cmd, Duration::from_secs(30), 1 << 20).await?;
        if ok {
            out = found;
            break;
        }
    }
    let v: serde_json::Value = serde_json::from_slice(&out).unwrap_or_default();
    let of = |s: &serde_json::Value| Some((u32::try_from(s["width"].as_u64()?).ok()?, u32::try_from(s["height"].as_u64()?).ok()?));
    let grid = v["stream_groups"].as_array().into_iter().flatten().flat_map(|g| g["components"].as_array().into_iter().flatten()).find_map(of);
    let plain = v["streams"].as_array().into_iter().flatten().filter_map(of).max_by_key(|(w, h)| u64::from(*w) * u64::from(*h));
    match grid.or(plain) {
        Some((w, h)) if w > 0 && h > 0 => Ok((w, h)),
        _ => Err(Error::download(ErrorCode::Unsupported, "That picture could not be read")),
    }
}

fn encoder(f: ImageFormat) -> (&'static str, &'static [&'static str]) {
    match f {
        ImageFormat::Jpg => ("jpg", &["-c:v", "mjpeg", "-q:v", "2", "-pix_fmt", "yuvj420p"]),
        ImageFormat::Png => ("png", &["-c:v", "png"]),
        ImageFormat::Webp => ("webp", &["-c:v", "libwebp", "-quality", "86"]),
        ImageFormat::Avif => ("avif", &["-c:v", "libaom-av1", "-still-picture", "1", "-crf", "26", "-cpu-used", "6", "-pix_fmt", "yuv420p"]),
    }
}

/// Pictures out of a video, or a picture in another format or size.
pub async fn pictures(
    tools: &Tools,
    input: &Path,
    dir: &Path,
    stem: &str,
    output: &Output,
    cancel: &CancellationToken,
    report: &mut impl FnMut(Progress),
) -> Result<()> {
    let Output::Image { format, at, every, sheet, width } = *output else {
        return Err(Error::invalid("Choose a picture format"));
    };
    report(Progress { step: Some("Making pictures".into()), ..Progress::default() });
    let (ext, mut encode) = encoder(format);
    if format == ImageFormat::Avif && !tools.ffmpeg_can("libaom-av1").await && tools.ffmpeg_can("libsvtav1").await {
        encode = &["-c:v", "libsvtav1", "-crf", "30", "-preset", "8", "-pix_fmt", "yuv420p"];
    }
    // Encoders need even sides, and a picture is never made larger.
    let scale = if width == 0 { "scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string() } else { format!("scale='min({},iw)':-2:flags=lanczos", width & !1) };
    let mut cmd = base(tools)?;
    let still = still_kind(input);
    match still {
        Some(kind) => {
            cmd.args(["-f", kind, "-i"]).arg(input_arg(input)).args(["-frames:v", "1"]);
            let keep = if format == ImageFormat::Png && width == 0 { "null".into() } else { scale };
            cmd.args(["-vf", &keep]);
        }
        None => {
            let m = probe(tools, input).await?;
            if m.video.is_none() {
                return Err(Error::invalid("That file has no picture"));
            }
            cmd.args(["-format_whitelist", FORMATS]);
            if sheet {
                // Twenty moments, evenly spread, on one page.
                let step = (m.duration / 20.0).max(0.04);
                let w = if width == 0 { 320 } else { (width / 4).clamp(80, 1920) & !1 };
                cmd.arg("-i").arg(input_arg(input));
                cmd.args([
                    "-vf",
                    &format!("fps=1/{step:.4}:start_time={:.4},scale={w}:-2,tile=4x5:padding=6:margin=6:color=0x111111", step / 2.0),
                    "-frames:v",
                    "1",
                ]);
            } else if every > 0.0 {
                let n = (m.duration / every).ceil();
                if n > 3000.0 {
                    return Err(Error::invalid("That would be more than 3000 pictures. Choose a longer time between them."));
                }
                cmd.arg("-i").arg(input_arg(input)).args(["-vf", &format!("fps=1/{every:.4}:start_time=0,{scale}")]);
            } else {
                // Some players count a little past the last picture.
                let at = at.min((m.duration - 0.2).max(0.0));
                cmd.args(["-ss", &format!("{at:.3}"), "-i"]).arg(input_arg(input)).args(["-frames:v", "1", "-vf", &scale]);
            }
            cmd.args(["-an", "-sn"]);
        }
    }
    cmd.args(encode);
    let many = still.is_none() && every > 0.0 && !sheet;
    // Our own name first: a % in a title would be read as a pattern.
    if many {
        cmd.args(["-f", "image2", "-fps_mode", "passthrough"]).arg(dir.join(format!("picture-%05d.{ext}")));
    } else if format == ImageFormat::Avif {
        cmd.arg(dir.join(format!("picture-00001.{ext}")));
    } else {
        cmd.args(["-update", "1", "-f", "image2"]).arg(dir.join(format!("picture-00001.{ext}")));
    }
    let (ok, err) = process::run(cmd, cancel, |_| {}).await?;
    if !ok {
        return Err(failed("The picture could not be made", &err));
    }
    let made: Vec<PathBuf> = files_in(dir).await?.into_iter().filter(|p| stem_of(p).starts_with("picture-")).collect();
    if made.is_empty() {
        return Err(Error::invalid("There is no picture at that moment"));
    }
    for (i, p) in made.iter().enumerate() {
        let name = if many { format!("{stem} {:04}.{ext}", i + 1) } else { format!("{stem}.{ext}") };
        tokio::fs::rename(p, dir.join(name)).await?;
    }
    Ok(())
}

// ---- documents ----------------------------------------------------------------

/// Pictures as the pages of one PDF. JPEG goes in as it is, the rest becomes JPEG.
pub async fn pdf(
    tools: &Tools,
    inputs: &[PathBuf],
    out: &Path,
    work: &Path,
    cancel: &CancellationToken,
    report: &mut impl FnMut(Progress),
) -> Result<()> {
    let mut pages = Vec::new();
    for (i, p) in inputs.iter().enumerate() {
        report(Progress { step: Some("Making pages".into()), downloaded: i as u64, total: Some(inputs.len() as u64), ..Progress::default() });
        let kind = still_kind(p).ok_or_else(|| Error::invalid("A PDF is made from pictures only"))?;
        let page = work.join(format!("page-{i}.jpg"));
        let mut cmd = base(tools)?;
        // White behind what is see-through; 3000 is sharp even on paper.
        cmd.args(["-f", kind, "-i"]).arg(input_arg(p));
        cmd.args([
            "-filter_complex",
            "[0:v]scale='min(3000,iw)':-2,format=rgba,split[a][b];[a]drawbox=c=white:t=fill:replace=1[w];[w][b]overlay=format=auto,format=yuvj420p",
            "-frames:v",
            "1",
            "-c:v",
            "mjpeg",
            "-q:v",
            "3",
            "-update",
            "1",
            "-f",
            "image2",
        ]);
        cmd.arg(&page);
        let (ok, err) = process::run(cmd, cancel, |_| {}).await?;
        if !ok {
            return Err(failed("A picture could not be read", &err));
        }
        let data = tokio::fs::read(&page).await?;
        let (w, h) = jpeg_size(&data).ok_or_else(|| Error::invalid("A picture could not be read"))?;
        pages.push((w, h, data));
    }
    tokio::fs::write(out, write_pdf(&pages)).await?;
    Ok(())
}

fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xff {
            return None;
        }
        let (kind, len) = (b[i + 1], usize::from(b[i + 2]) << 8 | usize::from(b[i + 3]));
        if matches!(kind, 0xc0..=0xcf) && !matches!(kind, 0xc4 | 0xc8 | 0xcc) {
            let n = |at: usize| u32::from(b[at]) << 8 | u32::from(b[at + 1]);
            return Some((n(i + 7), n(i + 5)));
        }
        i += 2 + len;
    }
    None
}

fn write_pdf(pages: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut at = Vec::new();
    let mut object = |out: &mut Vec<u8>, head: &str, stream: Option<&[u8]>| {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{head}\n", at.len()).bytes());
        if let Some(s) = stream {
            out.extend(b"stream\n");
            out.extend(s);
            out.extend(b"\nendstream\n");
        }
        out.extend(b"endobj\n");
    };
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + i * 3)).collect();
    object(&mut out, "<< /Type /Catalog /Pages 2 0 R >>", None);
    object(&mut out, &format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids.join(" ")), None);
    for (i, (w, h, data)) in pages.iter().enumerate() {
        // The long side of A4, whatever the picture is.
        let k = 842.0 / f64::from((*w).max(*h).max(1));
        let (pw, ph) = (f64::from(*w) * k, f64::from(*h) * k);
        let n = 3 + i * 3;
        object(
            &mut out,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /P {} 0 R >> >> /Contents {} 0 R >>",
                n + 1,
                n + 2
            ),
            None,
        );
        object(
            &mut out,
            &format!(
                "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",
                data.len()
            ),
            Some(data),
        );
        let draw = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /P Do Q");
        object(&mut out, &format!("<< /Length {} >>", draw.len()), Some(draw.as_bytes()));
    }
    let start = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for a in &at {
        out.extend(format!("{a:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", at.len() + 1).bytes());
    out
}

// ---- slide shows ----------------------------------------------------------------

/// Seconds each picture is seen, and seconds one melts into the next.
const SEEN: f64 = 4.0;
const MELT: f64 = 0.6;

/// Pictures one after the other, with the sound among the files as music. One
/// picture and one song make a video of the song.
pub async fn show(tools: &Tools, inputs: &[PathBuf], out: &Path, cancel: &CancellationToken, report: &mut impl FnMut(Progress)) -> Result<()> {
    report(Progress { step: Some("Making a slide show".into()), ..Progress::default() });
    let (mut stills, mut music) = (Vec::new(), Vec::new());
    for p in inputs {
        match still_kind(p) {
            Some(kind) => stills.push((p, kind)),
            None => {
                let m = probe(tools, p).await?;
                if m.video.is_some() || m.audio.is_none() {
                    return Err(Error::invalid("A slide show is made from pictures and music. Convert videos on their own."));
                }
                music.push((p, m.duration));
            }
        }
    }
    if stills.len() > 80 || music.len() > 1 {
        return Err(Error::invalid("A slide show can have up to 80 pictures and one piece of music"));
    }
    let n = stills.len();
    let length = music.first().map(|m| m.1);
    // With music, the pictures share its length; a single one stays for all of it.
    let seen = length.map_or(SEEN, |l| if n == 1 { l } else { (l / n as f64).max(1.5) }).max(1.0);
    let melt = if n > 1 { MELT.min(seen / 3.0) } else { 0.0 };
    let (w, h) = size_of(tools, stills[0].0, stills[0].1).await?;
    let (w, h) = if w >= h { (1920, 1080) } else { (1080, 1920) };
    let mut cmd = base(tools)?;
    for (p, kind) in &stills {
        cmd.args(["-f", kind, "-i"]).arg(input_arg(p));
    }
    for (p, _) in &music {
        cmd.args(["-format_whitelist", FORMATS, "-i"]).arg(input_arg(p));
    }
    let mut graph = String::new();
    for i in 0..n {
        let hold = seen + melt;
        graph.push_str(&format!(
            "[{i}:v]scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,format=yuv420p,loop=loop=-1:size=1:start=0,fps=30,trim=duration={hold:.3},setpts=PTS-STARTPTS,fps=30[p{i}];"
        ));
        // The second fps: ffmpeg 7 forgets the rate at setpts, and the fade needs it.
    }
    let mut last = "p0".to_string();
    for i in 1..n {
        graph.push_str(&format!("[{last}][p{i}]xfade=transition=fade:duration={melt:.3}:offset={:.3}[x{i}];", seen * i as f64));
        last = format!("x{i}");
    }
    graph.push_str(&format!("[{last}]null[v]"));
    cmd.args(["-filter_complex", &graph, "-map", "[v]"]);
    if music.is_empty() {
        cmd.args(["-t", &format!("{:.3}", seen * n as f64)]);
    } else {
        cmd.args(["-map", &format!("{n}:a:0"), "-c:a", "aac", "-b:a", "256k", "-ac", "2"]);
        cmd.args(["-t", &format!("{:.3}", length.unwrap_or(seen).min(seen * n as f64))]);
    }
    cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-tune", "stillimage", "-r", "30"]).arg(input_arg(out));
    let (ok, err) = process::run(cmd, cancel, |_| {}).await?;
    if ok { Ok(()) } else { Err(failed("The slide show could not be made", &err)) }
}

// ---- another order --------------------------------------------------------------

/// Backwards, there and back, or several times. Reversing needs every picture in
/// memory, so it is done two seconds at a time, from the end to the start.
pub async fn rebuild(tools: &Tools, input: &Path, r: &Request, cancel: &CancellationToken, report: &mut impl FnMut(Progress)) -> Result<PathBuf> {
    const PIECE: f64 = 2.0;
    let work = r.work.clone().ok_or_else(|| Error::invalid("There is no room to work in"))?;
    let m = probe(tools, input).await?;
    let (start, end) = r.clip.as_ref().map_or((0.0, m.duration), |c| (c.start, c.end.min(m.duration)));
    let length = end - start;
    let sound_only = m.video.is_none() || matches!(r.output, Output::Audio { .. });
    if length <= 0.0 {
        return Err(Error::invalid("The end time must come after the start time"));
    }
    if length * f64::from(r.edit.loops) * if r.edit.play == Play::Boomerang { 2.0 } else { 1.0 } > 4.0 * 3600.0 {
        return Err(Error::invalid("That would be longer than four hours"));
    }
    let count = (length / PIECE).ceil().max(1.0) as usize;
    let total = (count * if r.edit.play == Play::Boomerang { 2 } else { 1 }) as u64;
    let mut made = 0u64;
    let mut list = Vec::new();
    let directions: &[bool] = match r.edit.play {
        Play::Forward => &[false],
        Play::Backward => &[true],
        Play::Boomerang => &[false, true],
    };
    for backward in directions {
        for k in 0..count {
            let i = if *backward { count - 1 - k } else { k };
            let from = start + i as f64 * PIECE;
            let name = format!("turn-{}-{k}.mkv", u8::from(*backward));
            let mut cmd = base(tools)?;
            cmd.args(["-format_whitelist", FORMATS, "-ss", &format!("{from:.4}"), "-t", &format!("{:.4}", PIECE.min(end - from)), "-i"])
                .arg(input_arg(input));
            if sound_only {
                cmd.arg("-vn");
            } else {
                cmd.args(["-map", &format!("0:{}", m.video_index)]);
                cmd.args([
                    "-vf",
                    if *backward { "fps=30,reverse" } else { "fps=30" },
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-crf",
                    "14",
                    "-pix_fmt",
                    "yuv420p",
                ]);
            }
            if m.audio.is_some() {
                cmd.args(["-map", "0:a:0", "-c:a", "pcm_s16le", "-ar", "48000", "-ac", "2"]);
                // Every piece is exactly as long as its picture, or they drift apart.
                let exact = format!("apad=whole_dur={0:.4},atrim=duration={0:.4}", PIECE.min(end - from));
                cmd.args(["-af", &if *backward { format!("{exact},areverse") } else { exact }]);
            }
            cmd.arg(input_arg(&work.join(&name)));
            let (ok, err) = process::run(cmd, cancel, |_| {}).await?;
            if !ok {
                return Err(failed("It could not be turned around", &err));
            }
            list.push(format!("file '{name}'\n"));
            made += 1;
            report(Progress { step: Some("Turning it around".into()), downloaded: made, total: Some(total), ..Progress::default() });
        }
    }
    let once = list.concat();
    tokio::fs::write(work.join("turn.txt"), once.repeat(r.edit.loops.max(1) as usize)).await?;
    let out = work.join("turned.mkv");
    let mut cmd = base(tools)?;
    cmd.current_dir(&work).args(["-f", "concat", "-safe", "1", "-i", "turn.txt", "-c", "copy"]).arg(input_arg(&out));
    let (ok, err) = process::run(cmd, cancel, |_| {}).await?;
    if ok { Ok(out) } else { Err(failed("It could not be put together", &err)) }
}

// ---- text -----------------------------------------------------------------------

/// Turns the subtitles in a folder into plain text, unless the times are wanted.
pub async fn text(dir: &Path, timed: bool) -> Result<()> {
    let subs: Vec<PathBuf> = files_in(dir).await?.into_iter().filter(|p| p.extension().is_some_and(|e| e == "srt")).collect();
    if subs.is_empty() {
        return Err(Error::download(ErrorCode::Unavailable, "This one has no subtitles, so there is no text to save"));
    }
    if timed {
        return Ok(());
    }
    for p in subs {
        let raw = tokio::fs::read(&p).await?;
        tokio::fs::write(p.with_extension("txt"), plain(&String::from_utf8_lossy(&raw))).await?;
        tokio::fs::remove_file(&p).await?;
    }
    Ok(())
}

/// Automatic captions scroll: every line comes two or three times. Sentences are
/// put together again, and a pause starts a new paragraph.
fn plain(srt: &str) -> String {
    let time = |s: &str| {
        let p: Vec<f64> = s.trim().replace(',', ".").split(':').filter_map(|x| x.parse().ok()).collect();
        (p.len() == 3).then(|| p[0] * 3600.0 + p[1] * 60.0 + p[2])
    };
    let tag = regex::Regex::new(r"<[^>]*>|\{\\[^}]*\}").ok();
    let mut out = String::new();
    let (mut last, mut ended, mut begun) = (String::new(), None::<f64>, None::<f64>);
    for line in srt.lines().map(str::trim) {
        if let Some((a, b)) = line.split_once("-->") {
            begun = time(a);
            if let (Some(e), Some(s)) = (ended, begun)
                && s - e > 2.0
                && !out.is_empty()
                && !out.ends_with("\n\n")
            {
                out.push_str("\n\n");
            }
            ended = time(b);
            continue;
        }
        if line.is_empty() || begun.is_none() || line.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let text = tag.as_ref().map_or_else(|| line.to_string(), |t| t.replace_all(line, "").into_owned());
        let text = text.trim().replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">");
        if text.is_empty() || text == last {
            continue;
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push(' ');
        }
        out.push_str(&text);
        last = text;
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_become_readable() {
        let srt = "1\n00:00:00,000 --> 00:00:02,000\nhello there\n\n2\n00:00:02,000 --> 00:00:02,010\nhello there\n\n3\n00:00:02,010 --> 00:00:04,000\nhello there\n<i>my friend</i>\n\n4\n00:00:09,000 --> 00:00:10,000\n2024 was &amp; is\n";
        assert_eq!(plain(srt), "hello there my friend\n\n2024 was & is\n");
    }

    #[test]
    fn pictures_are_told_by_their_bytes() {
        assert_eq!(kind_of_bytes(b"\x89PNG\r\n\x1a\n"), Some("png_pipe"));
        assert_eq!(kind_of_bytes(b"\xff\xd8\xff\xe0"), Some("jpeg_pipe"));
        assert_eq!(kind_of_bytes(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp_pipe"));
        assert_eq!(kind_of_bytes(b"\0\0\0\x18ftypheic"), Some("mov"));
        assert_eq!(kind_of_bytes(b"\0\0\0\x18ftypisom"), None, "a video");
        assert_eq!(kind_of_bytes(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(kind_of_bytes(b"#EXTM3U"), None);
        assert_eq!(kind_of_bytes(b""), None);
    }

    #[test]
    fn a_pdf_points_at_its_parts() {
        let jpg = vec![0xff, 0xd8, 0xff, 0xc0, 0, 17, 8, 0, 100, 0, 200, 3, 0, 0, 0, 0];
        assert_eq!(jpeg_size(&jpg), Some((200, 100)));
        let pdf = write_pdf(&[(200, 100, jpg.clone()), (200, 100, jpg)]);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4") && text.ends_with("%%EOF\n") && text.contains("/Count 2"));
        let start: usize = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(pdf[start..].starts_with(b"xref\n0 9\n"));
        for (i, line) in String::from_utf8_lossy(&pdf[start..]).lines().skip(3).take(8).enumerate() {
            let at: usize = line[..10].parse().unwrap();
            assert!(pdf[at..].starts_with(format!("{} 0 obj", i + 1).as_bytes()));
        }
    }
}
