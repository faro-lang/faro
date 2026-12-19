//! Strict LF-delimited, byte-bounded solver responses. Never trim status text.
use std::io::{BufRead, Read};

use super::ProtocolError::{
    self, End, Eof, Io, Oversize, Start, Status, Trailer, Unknown, Version,
};

const LIMIT: usize = 4096;

pub(super) enum Response {
    Version(String),
    Status(bool),
    Eof,
}

pub(super) struct Frame {
    pub start: String,
    pub end: String,
    pub ordinal: usize,
}

impl Frame {
    pub fn new(id: u64, ordinal: usize) -> Self {
        Self {
            start: format!("begin_{id}_{ordinal}"),
            end: format!("end_{id}_{ordinal}"),
            ordinal,
        }
    }

    pub fn request(&self, script: &str) -> String {
        let start = &self.start;
        let end = &self.end;
        let check = if self.ordinal == 0 {
            ""
        } else {
            "(check-sat)\n"
        };
        format!("(reset)\n(echo \"{start}\")\n{script}{check}(echo \"{end}\")\n")
    }

    pub fn read(&self, stream: &mut impl BufRead) -> Result<Response, ProtocolError> {
        let mut bounded = stream.take(LIMIT as u64);
        let mut line = || {
            let mut bytes = Vec::new();
            bounded.read_until(b'\n', &mut bytes).map_err(|_| Io)?;
            if bytes.pop() != Some(b'\n') {
                return Err(if bounded.limit() == 0 { Oversize } else { Eof });
            }
            String::from_utf8(bytes).map_err(|_| Status)
        };
        if line()? != self.start {
            return Err(Start);
        }
        let payload = line()?;
        let response = if self.ordinal == 0 {
            let version = payload
                .strip_prefix("(:version \"")
                .and_then(|v| v.strip_suffix("\")"))
                .ok_or(Version)?;
            if !version.contains('.')
                || version
                    .split('.')
                    .any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err(Version);
            }
            Response::Version(version.to_owned())
        } else {
            match payload.as_str() {
                "sat" => Response::Status(true),
                "unsat" => Response::Status(false),
                "unknown" => return Err(Unknown),
                _ => return Err(Status),
            }
        };
        if line()? != self.end {
            return Err(End);
        }
        Ok(response)
    }
}

pub(super) fn eof(stream: &mut impl Read) -> Result<Response, ProtocolError> {
    match stream.read(&mut [0]) {
        Ok(0) => Ok(Response::Eof),
        Ok(_) => Err(Trailer),
        Err(_) => Err(Io),
    }
}
