//! 消息帧测试，覆盖连续读写、错误的报头和截断的正文。

use super::*;

/// 验证连续两帧按 UTF-8 字节数分隔，读完后报告文件结束。
#[test]
fn sequential_frames_use_utf8_byte_length() {
    let mut frames = Vec::new();
    write(&mut frames, "\"文🙂\"").unwrap();
    write(&mut frames, "{}").unwrap();
    assert!(frames.starts_with(b"Content-Length: 9\r\n\r\n"));
    let mut reader = frames.as_slice();
    let mut body = Vec::new();
    assert!(read(&mut reader, &mut body).unwrap());
    assert_eq!(body, "\"文🙂\"".as_bytes());
    assert!(read(&mut reader, &mut body).unwrap());
    assert_eq!(body, b"{}");
    assert!(!read(&mut reader, &mut body).unwrap());
}

/// 验证缺少或重复长度、超出上限和正文截断均返回错误。
#[test]
fn invalid_and_truncated_frames_are_rejected() {
    for frame in [
        "Content-Length: 2\n\n{}",
        "Content-Type: application/vscode-jsonrpc\r\n\r\n{}",
        "Content-Length: +2\r\n\r\n{}",
        "Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
        "Content-Length: 67108865\r\n\r\n",
        "Content-Length: 5\r\n\r\n{}",
    ] {
        assert!(
            read(&mut frame.as_bytes(), &mut Vec::new()).is_err(),
            "{frame:?}"
        );
    }
    let header = format!("X: {}\r\nContent-Length: 2\r\n\r\n{{}}", "x".repeat(8192));
    assert!(read(&mut header.as_bytes(), &mut Vec::new()).is_err());
}
