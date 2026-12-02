//! 大文件按块转成 UTF-8，编辑器和搜索都在同一份解码结果上按行定位。

use std::fs::File;
use std::io::{self, Seek, Write};

use winc_backend::fs::Handle;

use super::{DETECT_SAMPLE, UTF8_BOM, guess_legacy, mostly_utf8, region};

/// 按 GB18030 解码到关闭即删除的临时文件，返回副本和是否有损。副本含一个 UTF-8 BOM，
/// 因此原文开头即使恰好是 U+FEFF，打开副本时也会保留这个字符。
///
/// 自动识别时跳过开头的 ASCII，从第一个非 ASCII 字节附近取样；样本是 UTF-8、
/// 未猜中 GB18030 或全文不能无损解码时返回 `None`。`forced` 表示用户已指定 GB18030。
///
/// # Errors
///
/// 原文件读取失败或变短、临时文件无法创建或写入、`check` 报告取消时返回错误。
pub fn gb18030_copy(
    file: &Handle,
    size: u64,
    forced: bool,
    check: impl Fn() -> io::Result<()>,
) -> io::Result<Option<(File, bool)>> {
    let mut input = vec![0; DETECT_SAMPLE];
    let read = |at: u64, buf: &mut [u8]| -> io::Result<usize> {
        check()?;
        let want = (size - at).min(buf.len() as u64) as usize;
        if file.read_full(at, &mut buf[..want])? != want {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(want)
    };
    if !forced {
        let mut at = 0;
        loop {
            let n = read(at, &mut input)?;
            if n == 0 || (at == 0 && input[..n].starts_with(&UTF8_BOM)) {
                return Ok(None);
            }
            if let Some(i) = input[..n].iter().position(|b| !b.is_ascii()) {
                // 保留所在行的上下文；很长的 ASCII 行首不能占满整个样本。
                let start = memchr::memrchr(b'\n', &input[..i])
                    .map_or(0, |nl| nl + 1)
                    .max(i.saturating_sub(DETECT_SAMPLE / 2));
                at += start as u64;
                let n = read(at, &mut input)?;
                let sample = &input[..n];
                let valid_utf8 = match std::str::from_utf8(sample) {
                    Ok(_) => true,
                    Err(error) => error.error_len().is_none() && at + (n as u64) < size,
                };
                if valid_utf8
                    || mostly_utf8(sample)
                    || guess_legacy(sample, at + n as u64 == size, region()) != encoding_rs::GB18030
                {
                    return Ok(None);
                }
                break;
            }
            at += n as u64;
        }
    }

    let mut copy = winc_backend::local::scratch_file(&std::env::temp_dir())?;
    copy.write_all(&UTF8_BOM)?;
    let mut decoder = encoding_rs::GB18030.new_decoder_without_bom_handling();
    let mut output = vec![0; DETECT_SAMPLE];
    let mut at = 0;
    let mut damaged = false;
    loop {
        let n = read(at, &mut input)?;
        at += n as u64;
        let last = at == size;
        let mut rest = &input[..n];
        loop {
            let (result, consumed, written, errors) =
                decoder.decode_to_utf8(rest, &mut output, last);
            if errors && !forced {
                return Ok(None);
            }
            damaged |= errors;
            copy.write_all(&output[..written])?;
            rest = &rest[consumed..];
            if result == encoding_rs::CoderResult::InputEmpty {
                break;
            }
        }
        if last {
            copy.rewind()?;
            return Ok(Some((copy, damaged)));
        }
    }
}
