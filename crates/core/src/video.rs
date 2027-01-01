//! Shorts generation: script building, word timings, karaoke ASS
//! subtitles, and the ffmpeg filtergraph construction.
//!
//! The render itself runs ffmpeg (bundled in `bin/`) from the shell
//! crate; everything here is pure string/data building, unit-tested.

/// The exact sentence always appended to the spoken script.
pub const VIDEO_SUFFIX: &str = "For more information, check out this video's description";

/// Hashtags always appended to the YouTube title.
pub const YOUTUBE_TITLE_SUFFIX: &str = " #Shorts #fyp";
/// YouTube title hard limit.
pub const YOUTUBE_TITLE_MAX: usize = 100;

/// YouTube video title: the blog title (truncated to fit) plus the
/// always-on `#Shorts #fyp` suffix. Total never exceeds 100 chars.
pub fn youtube_title(blog_title: &str) -> String {
    let base = blog_title.trim();
    let budget = YOUTUBE_TITLE_MAX.saturating_sub(YOUTUBE_TITLE_SUFFIX.len());
    let truncated: String = if base.chars().count() > budget {
        let cut: String = base.chars().take(budget.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    } else {
        base.to_string()
    };
    format!("{truncated}{YOUTUBE_TITLE_SUFFIX}")
}

/// YouTube video description: X post text + blank line + article URL,
/// with `#fyp` guaranteed present (appended on its own line if the
/// post's own hashtags don't already include it).
pub fn youtube_description(x_text: &str, blog_url: &str) -> String {
    let mut desc = format!("{}\n\n{}", x_text.trim(), blog_url.trim());
    let has_fyp = desc.split_whitespace().any(|t| {
        t.trim_end_matches(['.', ',', '!', '?', ':', ';'])
            .eq_ignore_ascii_case("#fyp")
    });
    if !has_fyp {
        desc.push_str("\n\n#Shorts #fyp");
    }
    desc
}

#[derive(Debug, Clone, PartialEq)]
pub struct WordTiming {
    pub word: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SentenceTiming {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub words: Vec<WordTiming>,
}

/// Spoken script: Quick Description + the mandatory closing sentence.
pub fn script_for_video(description: &str) -> String {
    let base = description.trim();
    let mut script = String::new();
    script.push_str(base);
    if !base.is_empty() && !matches!(base.chars().last(), Some('.' | '!' | '?')) {
        script.push('.');
    }
    if !base.is_empty() {
        script.push(' ');
    }
    script.push_str(VIDEO_SUFFIX);
    script
}

/// Split text into sentences (keeps the punctuation with each piece).
pub fn split_sentences(text: &str) -> Vec<String> {
    const ABBREV: &[&str] = &[
        "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "vs", "etc", "e.g", "i.e", "u.s",
        "u.k",
    ];
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut current = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        current.push(ch);
        if matches!(ch, '.' | '!' | '?') {
            // Decimal/version numbers (1.4, 3.14) are not boundaries.
            let prev_digit = i > 0 && chars[i - 1].is_ascii_digit();
            let next_digit = i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
            if ch == '.' && prev_digit && next_digit {
                i += 1;
                continue;
            }
            // Consume a terminator run (ellipses, ?!, ...) as one end.
            let mut j = i + 1;
            while j < chars.len() && matches!(chars[j], '.' | '!' | '?') {
                current.push(chars[j]);
                j += 1;
            }
            let at_boundary = j >= chars.len() || chars[j].is_whitespace();
            if at_boundary {
                let last_word = current
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .trim_end_matches(['.', '!', '?'])
                    .to_lowercase();
                if !(ch == '.' && ABBREV.contains(&last_word.as_str())) {
                    let trimmed = current.trim().to_string();
                    if !trimmed.is_empty() {
                        out.push(trimmed);
                    }
                    current.clear();
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }
    let trimmed = current.trim().to_string();
    if !trimmed.is_empty() {
        out.push(trimmed);
    }
    out
}

/// Estimate word timings by allocating the audio duration in
/// proportion to word length (fallback when the TTS engine does not
/// report real word boundaries).
pub fn estimate_timings(sentences: &[String], total_duration: f64) -> Vec<SentenceTiming> {
    let total_weight: f64 = sentences
        .iter()
        .flat_map(|s| s.split_whitespace())
        .map(|w| (w.chars().count() + 1) as f64)
        .sum();
    if total_weight <= 0.0 || total_duration <= 0.0 {
        return Vec::new();
    }
    let per_weight = total_duration / total_weight;
    let mut cursor = 0.0f64;
    let mut result = Vec::new();
    for sentence in sentences {
        let start = cursor;
        let mut words = Vec::new();
        for raw in sentence.split_whitespace() {
            let w = (raw.chars().count() + 1) as f64 * per_weight;
            words.push(WordTiming {
                word: raw.to_string(),
                start: cursor,
                end: cursor + w,
            });
            cursor += w;
        }
        result.push(SentenceTiming {
            text: sentence.clone(),
            start,
            end: cursor,
            words,
        });
    }
    result
}

/// Group flat word timings into sentences (by the sentence texts).
pub fn group_words_into_sentences(
    sentence_texts: &[String],
    words: &[WordTiming],
) -> Vec<SentenceTiming> {
    let mut result = Vec::new();
    let mut idx = 0usize;
    for text in sentence_texts {
        let count = text.split_whitespace().count();
        let slice = &words[idx..(idx + count).min(words.len())];
        idx += count;
        if slice.is_empty() {
            continue;
        }
        result.push(SentenceTiming {
            text: text.clone(),
            start: slice.first().map(|w| w.start).unwrap_or(0.0),
            end: slice.last().map(|w| w.end).unwrap_or(0.0),
            words: slice.to_vec(),
        });
    }
    result
}

fn ass_timestamp(seconds: f64) -> String {
    let cs = (seconds.max(0.0) * 100.0).round() as i64;
    let h = cs / 360_000;
    let m = (cs % 360_000) / 6_000;
    let s = (cs % 6_000) / 100;
    let c = cs % 100;
    format!("{h}:{m:02}:{s:02}.{c:02}")
}

fn ass_escape(text: &str) -> String {
    text.replace('{', "\\{").replace('}', "\\}")
}

/// Build an ASS subtitle file with karaoke-style highlighting.
/// Words are grouped into short chunks (max 4 words per on-screen
/// event, lower-third placement) so a long sentence never becomes a
/// wall of text covering the frame. Within a chunk, words flip from
/// white (upcoming) to yellow (spoken) via \kf sweep tags.
pub fn build_ass(sentences: &[SentenceTiming]) -> String {
    const MAX_WORDS_PER_EVENT: usize = 4;
    let mut out = String::new();
    out.push_str("[Script Info]\n");
    out.push_str("ScriptType: v4.00+\n");
    out.push_str("PlayResX: 1080\nPlayResY: 1920\n\n");
    out.push_str("[V4+ Styles]\n");
    out.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    out.push_str("Style: Default,Arial,58,&H0000FFFF,&H00FFFFFF,&H00000000,&H64000000,-1,0,0,0,100,100,0,0,1,6,2,2,60,60,270,1\n\n");
    out.push_str("[Events]\n");
    out.push_str(
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    for sentence in sentences {
        let mut i = 0usize;
        while i < sentence.words.len() {
            let end_idx = (i + MAX_WORDS_PER_EVENT).min(sentence.words.len());
            let chunk = &sentence.words[i..end_idx];
            let start = chunk.first().map(|w| w.start).unwrap_or(0.0);
            let end = chunk
                .last()
                .map(|w| w.end.max(w.start + 0.3))
                .unwrap_or(start + 0.3);
            let mut line = String::from("{\\an2}");
            let mut prev_dur_cs: i64 = 0;
            for (j, w) in chunk.iter().enumerate() {
                let d = if j == 0 { 0 } else { prev_dur_cs };
                line.push_str(&format!("{{\\kf{d}}}"));
                line.push_str(&ass_escape(&w.word));
                if j + 1 < chunk.len() {
                    line.push(' ');
                }
                prev_dur_cs = ((w.end - w.start) * 100.0).round() as i64;
            }
            out.push_str(&format!(
                "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
                ass_timestamp(start),
                ass_timestamp(end),
                line
            ));
            i = end_idx;
        }
    }
    out
}

fn escape_filter_path(path: &str) -> String {
    path.replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}

/// Everything needed to render one Short.
#[derive(Debug, Clone)]
pub struct VideoBuildParams {
    /// Original (non-WebP) hero images, cycled per sentence.
    pub hero_paths: Vec<String>,
    pub audio_path: String,
    pub ass_path: String,
    /// (pose path, sentence start, sentence end) for mascot overlays.
    pub mascot_poses: Vec<(String, f64, f64)>,
    /// Sentence timings (for hero cycling + mascot sync).
    pub sentences: Vec<SentenceTiming>,
    pub total_duration: f64,
    pub output_path: String,
}

/// Build the full ffmpeg argument list for a 1080x1920 Short:
/// blurred drifting hero background, sharp hero revealed by an
/// expanding center crop (the reliable ffmpeg approximation of a
/// circular reveal), karaoke subtitles burned in, mascot poses
/// swapped per sentence with a pop scale.
pub fn build_ffmpeg_args(p: &VideoBuildParams) -> Vec<String> {
    let fps = 30;
    let mut args: Vec<String> = vec!["-y".into()];
    let n_heroes = p.hero_paths.len().max(1);

    // Segment boundaries: sentences round-robin across heroes,
    // consecutive sentences with the same hero merge into one segment.
    #[derive(Clone)]
    struct Segment {
        hero: usize,
        start: f64,
        end: f64,
    }
    let mut segments: Vec<Segment> = Vec::new();
    for (i, s) in p.sentences.iter().enumerate() {
        let hero = i % n_heroes;
        if let Some(last) = segments.last_mut() {
            if last.hero == hero && (last.end - s.start).abs() < 0.01 {
                last.end = s.end;
                continue;
            }
        }
        segments.push(Segment {
            hero,
            start: s.start,
            end: s.end,
        });
    }
    if segments.is_empty() {
        segments.push(Segment {
            hero: 0,
            start: 0.0,
            end: p.total_duration,
        });
    }
    if let Some(last) = segments.last_mut() {
        last.end = p.total_duration.max(last.end);
    }

    // Inputs: heroes (or a dark color source), audio, mascot poses.
    if p.hero_paths.is_empty() {
        args.push("-f".into());
        args.push("lavfi".into());
        args.push("-i".into());
        args.push("color=c=0x14151a:s=1080x1920:r=30".into());
    } else {
        for h in &p.hero_paths {
            args.push("-loop".into());
            args.push("1".into());
            args.push("-framerate".into());
            args.push(fps.to_string());
            args.push("-i".into());
            args.push(h.clone());
        }
    }
    let audio_input = args.iter().filter(|a| *a == "-i").count();
    args.push("-i".into());
    args.push(p.audio_path.clone());

    let mut mascot_input_start = audio_input + 1;
    let mascot_first_input = mascot_input_start;
    for (path, _, _) in &p.mascot_poses {
        args.push("-loop".into());
        args.push("1".into());
        args.push("-framerate".into());
        args.push(fps.to_string());
        args.push("-i".into());
        args.push(path.clone());
        mascot_input_start += 1;
    }
    // Circular-reveal mask sources (one lavfi color input per
    // segment; alpha is generated per-frame by geq in the graph).
    // mascot_input_start was incremented per pose above, so it now
    // points at the first free input index.
    let mask_input_start = mascot_input_start;
    if !p.hero_paths.is_empty() {
        for seg in &segments {
            let dur = (seg.end - seg.start).max(0.1);
            args.push("-f".into());
            args.push("lavfi".into());
            args.push("-i".into());
            args.push(format!("color=c=black:s=270x480:r=30:d={dur:.3}"));
        }
    }


    // Filter graph.
    let mut fc: Vec<String> = Vec::new();
    let mut current = String::new();
    for (si, seg) in segments.iter().enumerate() {
        let dur = (seg.end - seg.start).max(0.1);
        // Blurred backdrop + sharp foreground revealed by an
        // expanding circular mask (generated at quarter resolution
        // with geq, upscaled smooth, applied via alphamerge), then
        // faded out through alpha over its own backdrop into the
        // next shot. All timings are segment-local; no per-frame
        // crop expressions, so this runs on any ffmpeg >= 5.
        let frames = (dur * fps as f64).ceil() as u64;
        let fade_out_start = (dur - 0.55).max(0.0);
        fc.push(format!(
            "[{}:v]scale=1240:2200:force_original_aspect_ratio=increase,crop=1240:2200,gblur=sigma=22,eq=brightness='0.02*sin(2*PI*t/3.5)':saturation=1.12,setsar=1,crop=1080:1920,trim=end_frame={frames},setpts=PTS-STARTPTS[bg{si}]",
            seg.hero
        ));
        if !p.hero_paths.is_empty() {
            // alphamerge reads the mask's luminance (format
            // negotiation may drop an alpha plane), so render the
            // circle as white-on-black luminance, not RGBA alpha.
            fc.push(format!(
                "[{mask}:v]format=gray,geq=lum='clip((300*clip(N/36,0,1)-hypot(X-135,Y-240))/15,0,1)*255',scale=1080:1920:flags=bicubic,trim=end_frame={frames},setpts=PTS-STARTPTS[mask{si}]",
                mask = mask_input_start + si
            ));
            fc.push(format!(
                "[{}:v]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,format=rgba[fgraw{si}]",
                seg.hero
            ));
            fc.push(format!(
                "[fgraw{si}][mask{si}]alphamerge,fade=t=out:st={fade_out:.3}:d=0.5:alpha=1,trim=end_frame={frames},setpts=PTS-STARTPTS[fg{si}]",
                fade_out = fade_out_start
            ));
            fc.push(format!("[bg{si}][fg{si}]overlay=0:0[seg{si}]"));
        } else {
            fc.push(format!("[bg{si}]null[seg{si}]"));
        }
        current = format!("seg{si}");
    }
    // Concat segments.
    if segments.len() > 1 {
        let ins: String = segments
            .iter()
            .enumerate()
            .map(|(i, _)| format!("[seg{i}]"))
            .collect::<Vec<_>>()
            .join("");
        fc.push(format!("{ins}concat=n={}:v=1:a=0[vbase]", segments.len()));
        current = "vbase".into();
    }
    // Mascot poses: one overlay per sentence window, fading in/out
    // at the window edges (static size — animated scale widths break
    // overlay negotiation on some ffmpeg builds).
    for (mi, (_, start, end)) in p.mascot_poses.iter().enumerate() {
        let next = format!("vm{mi}");
        let fade_out = (end - 0.18).max(*start);
        fc.push(format!(
            "[{}:v]format=rgba,scale=240:-2,fade=t=in:st={start:.3}:d=0.18:alpha=1,fade=t=out:st={fade_out:.3}:d=0.18:alpha=1[mascot{mi}]",
            mascot_first_input + mi,
            start = start,
            fade_out = fade_out
        ));
        fc.push(format!(
            "[{current}][mascot{mi}]overlay=x=W-w-36:y=H-h-430:enable='between(t,{start:.3},{end:.3})':eof_action=pass[{next}]",
            start = start,
            end = end
        ));
        current = next;
    }
    // Karaoke subtitles last.
    fc.push(format!(
        "[{current}]subtitles='{path}'[vout]",
        path = escape_filter_path(&p.ass_path)
    ));

    args.push("-filter_complex".into());
    args.push(fc.join(";"));
    args.push("-map".into());
    args.push("[vout]".into());
    args.push("-map".into());
    args.push(format!("{audio_input}:a"));
    args.push("-c:v".into());
    args.push("libx264".into());
    args.push("-preset".into());
    args.push("medium".into());
    args.push("-crf".into());
    args.push("20".into());
    args.push("-pix_fmt".into());
    args.push("yuv420p".into());
    args.push("-c:a".into());
    args.push("aac".into());
    args.push("-b:a".into());
    args.push("128k".into());
    args.push("-shortest".into());
    args.push("-movflags".into());
    args.push("+faststart".into());
    args.push(p.output_path.clone());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_always_appends_suffix_sentence() {
        assert_eq!(
            script_for_video("New post is live"),
            "New post is live. For more information, check out this video's description"
        );
        assert_eq!(
            script_for_video("Done already."),
            "Done already. For more information, check out this video's description"
        );
    }

    #[test]
    fn sentence_splitting() {
        let s = split_sentences("First one. Second? Third! trailing");
        assert_eq!(s, vec!["First one.", "Second?", "Third!", "trailing"]);
    }

    #[test]
    fn estimated_timings_cover_duration() {
        let sentences = split_sentences(&script_for_video("One two three. Four five."));
        let timings = estimate_timings(&sentences, 10.0);
        assert!((timings.last().unwrap().end - 10.0).abs() < 0.001);
        assert!(timings[0].words[0].start >= 0.0);
        // Longer words get more time.
        let t = estimate_timings(&["a supercalifragilistic word".to_string()], 3.0);
        assert!(t[0].words[1].end - t[0].words[1].start > t[0].words[0].end - t[0].words[0].start);
    }

    #[test]
    fn sentence_splitting_handles_decimals_and_abbrev() {
        let s = split_sentences("Somnia 1.4 is out. Dr. Smith said pi is 3.14! Wait... really?");
        assert_eq!(
            s,
            vec![
                "Somnia 1.4 is out.",
                "Dr. Smith said pi is 3.14!",
                "Wait...",
                "really?"
            ]
        );
        assert!(youtube_description("post #fyp, nice", "https://x.co/a").contains("#fyp,"));
        assert!(!youtube_description("post #fyp, nice", "https://x.co/a").contains("#Shorts"));
    }

    #[test]
    fn ass_karaoke_highlighting() {
        let sentences = vec![SentenceTiming {
            text: "Hello brave new world".into(),
            start: 0.0,
            end: 2.0,
            words: vec![
                WordTiming {
                    word: "Hello".into(),
                    start: 0.0,
                    end: 0.5,
                },
                WordTiming {
                    word: "brave".into(),
                    start: 0.5,
                    end: 1.1,
                },
                WordTiming {
                    word: "new".into(),
                    start: 1.1,
                    end: 1.5,
                },
                WordTiming {
                    word: "world".into(),
                    start: 1.5,
                    end: 2.0,
                },
            ],
        }];
        let ass = build_ass(&sentences);
        assert!(ass.contains("&H0000FFFF,"), "spoken words yellow (primary)");
        assert!(ass.contains("\\kf0"), "karaoke sweep starts immediately");
        assert!(ass.contains("\\kf50"), "next word flips after 0.5s");
        assert!(
            ass.contains("Dialogue: 0,0:00:00.00,0:00:02.00"),
            "one chunked event covering the sentence: {ass}"
        );
        assert!(ass.contains(",6,2,2,"), "outline 6 in style");
        assert_eq!(ass.matches("Dialogue:").count(), 1, "4 words = 1 chunk event");
    }

    #[test]
    fn ffmpeg_args_cover_pipeline() {
        let sentences = estimate_timings(
            &split_sentences("First sentence here. Second one follows."),
            6.0,
        );
        let params = VideoBuildParams {
            hero_paths: vec!["hero1.png".into(), "hero2.png".into()],
            audio_path: "audio.wav".into(),
            ass_path: "subs.ass".into(),
            mascot_poses: vec![
                ("pose1.png".into(), sentences[0].start, sentences[0].end),
                ("pose2.png".into(), sentences[1].start, sentences[1].end),
            ],
            sentences,
            total_duration: 6.0,
            output_path: "short.mp4".into(),
        };
        let args = build_ffmpeg_args(&params);
        let fc = args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1].clone();
        assert!(fc.contains("gblur"), "blurred bg");
        assert!(fc.contains("subtitles="), "karaoke burn-in");
        assert!(fc.contains("alphamerge"), "circular reveal via mask");
        assert!(fc.contains("geq="), "mask generated with geq");
        assert!(!fc.contains("clamp("), "no clamp() anywhere");
        assert!(fc.contains("enable='between(t,"), "timed overlays");
        assert!(
            args.contains(&"1080x1920".to_string()) || fc.contains("crop=1080:1920"),
            "vertical frame"
        );
        assert_eq!(args.last().unwrap(), "short.mp4");
    }

    #[test]
    fn youtube_title_and_description() {
        assert_eq!(youtube_title("Hello World"), "Hello World #Shorts #fyp");
        let long = youtube_title(&"x".repeat(200));
        assert_eq!(long.chars().count(), 100);
        assert!(long.ends_with(" #Shorts #fyp"));
        let d = youtube_description("Desc text\n#rust", "https://example.com/a/");
        assert!(d.contains("https://example.com/a/"));
        assert!(d.ends_with("#Shorts #fyp"));
        let d2 = youtube_description("Desc #fyp", "https://example.com/a/");
        assert!(
            !d2.contains("#Shorts #fyp"),
            "no duplicate append when #fyp present: {d2}"
        );
    }

    #[test]
    fn ffmpeg_no_hero_fallback_uses_color_source() {
        let params = VideoBuildParams {
            hero_paths: vec![],
            audio_path: "a.wav".into(),
            ass_path: "s.ass".into(),
            mascot_poses: vec![],
            sentences: vec![],
            total_duration: 5.0,
            output_path: "o.mp4".into(),
        };
        let args = build_ffmpeg_args(&params);
        assert!(args.iter().any(|a| a.contains("color=c=")));
    }

    #[test]
    fn ass_chunks_words_max_four_per_event() {
        let sentences = estimate_timings(
            &split_sentences("One two three four five six seven eight nine."),
            9.0,
        );
        let ass = build_ass(&sentences);
        let dialogues: Vec<&str> = ass
            .lines()
            .filter(|l| l.starts_with("Dialogue:"))
            .collect();
        assert_eq!(dialogues.len(), 3, "9 words -> 4+4+1 events: {ass}");
        for d in &dialogues {
            let text = d.rsplit(',').next().unwrap_or("");
            let mut clean = String::new();
            let mut in_tag = false;
            for ch in text.chars() {
                match ch {
                    '{' => in_tag = true,
                    '}' => in_tag = false,
                    _ if !in_tag => clean.push(ch),
                    _ => {}
                }
            }
            let wc = clean.split_whitespace().count();
            assert!((1..=4).contains(&wc), "chunk word count {wc}: {text}");
            assert!(text.contains("\\kf"), "karaoke tag missing: {text}");
        }
    }
}
