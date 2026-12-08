//! 本地回环唤醒通道：第二实例发送一行请求并等待确认，原实例把请求投递到有界队列。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{Sender, TrySendError};

use super::InstanceMessage;

const MAX_LINE: usize = 128;
const IO_TIMEOUT: Duration = Duration::from_millis(1_500);
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const ACK: &[u8] = b"ok\n";

/// 路由令牌只允许短 ASCII 标识，避免把任意内容送进应用层。
pub fn is_valid_route_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 64
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

pub(super) fn request_line(route: Option<&str>) -> String {
    match route.filter(|token| is_valid_route_token(token)) {
        Some(token) => format!("show {token}\n"),
        None => "show\n".to_owned(),
    }
}

pub(super) fn parse_request(line: &str) -> Option<InstanceMessage> {
    let line = line.trim_end_matches(['\r', '\n']);
    if line == "show" {
        return Some(InstanceMessage::Show { route: None });
    }
    let token = line.strip_prefix("show ")?;
    is_valid_route_token(token).then(|| InstanceMessage::Show {
        route: Some(token.to_owned()),
    })
}

/// 监听线程；Drop 时自连接唤醒阻塞中的 accept 并等待线程结束。
pub(super) struct Listener {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    pub(super) fn port(&self) -> u16 {
        self.port
    }
}

pub(super) fn spawn(sender: Sender<InstanceMessage>) -> std::io::Result<Listener> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread = thread::Builder::new()
        .name("fastnote-instance".to_owned())
        .spawn(move || {
            for stream in listener.incoming() {
                if thread_stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { break };
                serve(stream, &sender, &thread_stop);
            }
        })?;
    Ok(Listener {
        port,
        stop,
        thread: Some(thread),
    })
}

fn serve(mut stream: TcpStream, sender: &Sender<InstanceMessage>, stop: &AtomicBool) {
    if stop.load(Ordering::SeqCst) {
        return;
    }
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let Ok(peer) = stream.try_clone() else {
        return;
    };
    let mut line = Vec::new();
    if BufReader::new(peer)
        .take(MAX_LINE as u64)
        .read_until(b'\n', &mut line)
        .is_err()
    {
        return;
    }
    let Ok(text) = std::str::from_utf8(&line) else {
        tracing::warn!("instance wake request is not valid UTF-8");
        return;
    };
    let Some(message) = parse_request(text) else {
        // 不确认非法请求，发送方会按未送达处理。
        tracing::warn!("instance wake request rejected");
        return;
    };
    match sender.try_send(message) {
        Ok(()) => {
            let _ = stream.write_all(ACK);
            let _ = stream.flush();
        }
        Err(TrySendError::Full(_)) => {
            tracing::warn!("instance wake queue full, request dropped");
        }
        Err(TrySendError::Disconnected(_)) => {}
    }
    let _ = stream.shutdown(Shutdown::Both);
}

/// 唤醒已运行实例；只有收到确认才视为送达。
pub(super) fn notify(port: u16, route: Option<&str>) -> std::io::Result<()> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(request_line(route).as_bytes())?;
    stream.flush()?;
    let mut ack = [0u8; 3];
    stream.read_exact(&mut ack)?;
    if ack == ACK {
        Ok(())
    } else {
        Err(std::io::Error::other("unexpected instance acknowledgement"))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // 自连接只用于唤醒阻塞中的 accept；线程在处理前会检查停止标记。
        if let Ok(stream) = TcpStream::connect(("127.0.0.1", self.port)) {
            let _ = stream.shutdown(Shutdown::Both);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::bounded;

    use super::*;

    #[test]
    fn test_request_line_only_carries_valid_route_tokens() {
        assert_eq!(request_line(None), "show\n");
        assert_eq!(request_line(Some("today")), "show today\n");
        for token in ["", "今日任务", "a b", "a\nb", &"x".repeat(65)] {
            assert_eq!(request_line(Some(token)), "show\n", "{token:?}");
        }
    }

    #[test]
    fn test_parse_request_accepts_show_with_and_without_route() {
        assert_eq!(
            parse_request("show\n"),
            Some(InstanceMessage::Show { route: None })
        );
        assert_eq!(
            parse_request("show today\r\n"),
            Some(InstanceMessage::Show {
                route: Some("today".to_owned())
            })
        );
        for line in ["", "show ", "show 今日任务\n", "quit\n", "show today now\n"] {
            assert_eq!(parse_request(line), None, "{line:?}");
        }
    }

    #[test]
    fn test_notify_is_acknowledged_only_after_the_message_is_queued() {
        let (sender, receiver) = bounded(1);
        let listener = spawn(sender).unwrap();
        notify(listener.port(), Some("today")).unwrap();
        assert_eq!(
            receiver.recv().unwrap(),
            InstanceMessage::Show {
                route: Some("today".to_owned())
            }
        );
    }

    #[test]
    fn test_notify_fails_when_no_instance_listens() {
        let (sender, receiver) = bounded(1);
        let listener = spawn(sender).unwrap();
        let port = listener.port();
        drop(listener);
        drop(receiver);
        assert!(notify(port, None).is_err());
    }

    #[test]
    fn test_invalid_request_is_not_acknowledged() {
        let (sender, receiver) = bounded(1);
        let listener = spawn(sender).unwrap();
        let address = SocketAddr::from(([127, 0, 0, 1], listener.port()));
        let mut stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).unwrap();
        stream.write_all(b"quit\n").unwrap();
        let mut ack = [0u8; 3];
        assert!(stream.read_exact(&mut ack).is_err());
        assert!(receiver.try_recv().is_err());
    }
}
