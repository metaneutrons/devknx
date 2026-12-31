// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder

//! Attach a read-only viewer to an existing daemon session over OpenSSH.
use crate::interface::DisplayCapture;
use devknx::ipc::IpcMessage;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

fn command(host: &str, endpoint: &str) -> Result<Command, String> {
    // ssh joins the remote command into a shell string. Accept only the
    // literal URL alphabet needed for a numeric KNXnet/IP address.
    if host.is_empty()
        || host.starts_with('-')
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-@".contains(&c))
    {
        return Err("Use an SSH host alias or user@hostname.".into());
    }
    if !endpoint
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b":./".contains(&c))
        || knx_rs_ip::parse_url(endpoint).is_err()
    {
        return Err("Use a KNX endpoint such as tunnel://192.168.1.10:3671.".into());
    }
    let mut cmd = Command::new("ssh");
    cmd.args([
        "-T",
        "-oBatchMode=yes",
        "-oStrictHostKeyChecking=yes",
        "-oForwardAgent=no",
        "-oClearAllForwardings=yes",
        "-oConnectTimeout=10",
        "-oServerAliveInterval=15",
        "--",
        host,
        "devknx",
        "follow",
        "--endpoint",
        endpoint,
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    Ok(cmd)
}

pub struct Remote {
    child: Child,
    messages: Receiver<Result<IpcMessage, String>>,
    pub rows: Vec<DisplayCapture>,
    pub status: String,
    pub host: String,
    pub ended: bool,
    endpoint: String,
    attempts: u8,
    was_live: bool,
    pub retry: Option<Instant>,
    pub gap: bool,
    diagnosis: Receiver<&'static str>,
}

impl Remote {
    pub fn open(host: &str, endpoint: &str) -> Result<Self, String> {
        let mut session = Self::spawn(host, &mut command(host, endpoint)?)?;
        endpoint.clone_into(&mut session.endpoint);
        Ok(session)
    }

    fn spawn(host: &str, cmd: &mut Command) -> Result<Self, String> {
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start OpenSSH: {e}"))?;
        let (report, diagnosis) = mpsc::sync_channel(1);
        if let Some(stderr) = child.stderr.take() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stderr);
                loop {
                    let mut line = Vec::new();
                    match reader.by_ref().take(4096).read_until(b'\n', &mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if let Some(hint) = ssh_advice(&String::from_utf8_lossy(&line)) {
                                let _ = report.try_send(hint);
                            }
                        }
                    }
                }
            });
        }
        let stdout = child.stdout.take().expect("piped stdout");
        let (tx, messages) = mpsc::sync_channel(256);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = Vec::new();
                match reader.by_ref().take(65536).read_until(b'\n', &mut line) {
                    Ok(0) => break,
                    Ok(_) if line.ends_with(b"\n") => {
                        let Ok(message) = serde_json::from_slice::<IpcMessage>(&line) else {
                            let _ = tx.send(Err("Unexpected output from remote devknx".into()));
                            break;
                        };
                        if tx.send(Ok(message)).is_err() {
                            break;
                        }
                    }
                    _ => {
                        let _ = tx.send(Err("Incomplete SSH message".into()));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            messages,
            rows: Vec::new(),
            status: "Connecting over SSH…".into(),
            host: host.to_owned(),
            ended: false,
            endpoint: String::new(),
            attempts: 0,
            was_live: false,
            retry: None,
            gap: false,
            diagnosis,
        })
    }

    pub fn reconnect(&mut self) {
        self.retry = None;
        match Self::open(&self.host, &self.endpoint) {
            Ok(mut next) => {
                next.rows = std::mem::take(&mut self.rows);
                next.was_live = self.was_live;
                next.gap = self.gap;
                next.attempts = self.attempts;
                *self = next;
            }
            Err(reason) => self.status = reason,
        }
    }

    pub fn poll(&mut self) {
        if self.ended {
            if let Ok(reason) = self.diagnosis.try_recv() {
                self.status = reason.to_owned();
                self.retry = None;
            }
            if self.retry.is_some_and(|at| Instant::now() >= at) {
                self.reconnect();
            }
            return;
        }
        for _ in 0..500 {
            match self.messages.try_recv() {
                Ok(Ok(IpcMessage::State { value, .. })) => {
                    use devknx::ipc::WireState;
                    if matches!(value, WireState::Connected { .. }) {
                        self.was_live = true;
                        self.attempts = 0;
                    } else if self.was_live {
                        self.gap = true;
                    }
                    self.status = match value {
                        WireState::Idle => "Waiting for a connection".into(),
                        WireState::Connecting { attempt } => {
                            format!("Connecting · attempt {attempt}")
                        }
                        WireState::Connected { endpoint } => format!("Live · {endpoint}"),
                        WireState::WaitingRetry { reason, delay_ms } => {
                            format!("{reason} · retry in {} s", delay_ms.div_ceil(1000))
                        }
                        WireState::Stopped => "Monitoring stopped".into(),
                        WireState::StorageFailed { reason } => {
                            format!("Recording failed · {reason}")
                        }
                    };
                }
                Ok(Ok(msg @ IpcMessage::Capture { .. })) => {
                    if let Some(row) = crate::history::display(
                        msg,
                        devknx::enrichment::CaptureEnrichment::default(),
                    ) {
                        self.rows.push(row);
                    }
                }
                Ok(Ok(IpcMessage::Lagged { count, .. })) => {
                    self.gap = true;
                    self.status = format!("{count} events missed");
                }
                Ok(Ok(_)) => {}
                Ok(Err(reason)) => {
                    self.gap |= self.was_live;
                    self.status = reason;
                    self.ended = true;
                    let _ = self.child.kill();
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.gap |= self.was_live;
                    self.status = "SSH closed. Check the host and active KNX session.".into();
                    if self.was_live && self.attempts < 3 {
                        self.attempts += 1;
                        self.retry = Some(Instant::now() + Duration::from_secs(1 << self.attempts));
                    }
                    self.ended = true;
                    break;
                }
            }
        }
        let excess = self.rows.len().saturating_sub(5000);
        self.rows.drain(..excess);
    }
}

fn ssh_advice(line: &str) -> Option<&'static str> {
    let line = line.to_ascii_lowercase();
    if line.contains("host key") || line.contains("identification has changed") {
        Some("Verify the host fingerprint with its administrator before reconnecting.")
    } else if line.contains("permission denied") {
        Some("SSH sign-in failed. Check the account and SSH key.")
    } else if line.contains("devknx") && line.contains("not found") {
        Some("Check that devknx is installed on the host and available in its SSH path.")
    } else {
        None
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authentication_failures_need_manual_review() {
        assert!(ssh_advice("Host key verification failed").is_some());
        assert!(ssh_advice("Permission denied (publickey)").is_some());
        assert!(ssh_advice("Connection reset").is_none());
    }
    #[cfg(unix)]
    #[test]
    fn reads_daemon_messages_and_reports_end_of_stream() {
        let msg = IpcMessage::Capture {
            id: Some(44),
            observed_at_ms: 1234,
            endpoint: "tunnel://192.0.2.1:3671".into(),
            direction: "received".into(),
            source: "1.1.1".into(),
            destination: "1/2/3".into(),
            service: "Write".into(),
            raw_cemi: "2900".into(),
        };
        let mut fixture = Command::new("printf");
        fixture
            .arg("%s\n")
            .arg(serde_json::to_string(&msg).unwrap())
            .stdout(Stdio::piped());
        let mut remote = Remote::spawn("test", &mut fixture).unwrap();
        remote.was_live = true;
        let start = std::time::Instant::now();
        while !remote.ended && start.elapsed() < std::time::Duration::from_secs(5) {
            remote.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(remote.ended);
        assert!(remote.retry.is_some() && remote.gap);
        assert_eq!(remote.rows.len(), 1);
        assert_eq!(remote.rows[0].destination, "1/2/3");
        assert_eq!(remote.rows[0].id, Some(44));
    }

    #[test]
    fn only_a_literal_endpoint_reaches_the_remote_shell() {
        let url = "tunnel://192.0.2.1:3671";
        assert!(command("pi@knx-box", url).is_ok());
        assert!(command("-V", url).is_err());
        assert!(command("pi", &format!("{url};echo")).is_err());
        assert!(command("pi", &format!("{url}\n")).is_err());
    }
}
