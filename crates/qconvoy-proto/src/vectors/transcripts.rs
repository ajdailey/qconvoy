//! Receiver transcripts: plaintext frames and caller inputs with the replies
//! and actions the receiver state machine produces.

use serde_json::{Value, json};

use super::describe::{action, frame, state};
use super::{FILE_SIZE, NOW, file, id};
use crate::frame::{Disposition, Frame, Offer};
use crate::limits::CHUNK_SIZE;
use crate::receiver::{
    Elsewhere, LandedRecord, LandingFailure, OfferRecords, ReceiverConfig, ReceiverMachine,
    StagedRecord,
};

pub const CONFIG: ReceiverConfig = ReceiverConfig {
    max_file_size: 0,
    resume_retention_secs: 86_400,
};

struct Session {
    machine: ReceiverMachine,
    steps: Vec<Value>,
}

impl Session {
    fn new() -> Session {
        let (machine, actions) = ReceiverMachine::start(CONFIG);
        let mut s = Session {
            machine,
            steps: Vec::new(),
        };
        s.push(json!({"input": "start"}), &actions);
        s
    }

    fn push(&mut self, input: Value, actions: &[crate::receiver::Action]) {
        self.steps.push(json!({
            "input": input,
            "actions": actions.iter().map(action).collect::<Vec<_>>(),
            "state": state(self.machine.state()),
        }));
    }

    fn receive(&mut self, f: &Frame) {
        let actions = self.machine.on_plaintext(&f.encode().unwrap());
        self.push(json!({"receive": frame(f)}), &actions);
    }

    fn chunk(&mut self, source: &str, content: &[u8], index: u64) {
        let start = (index * CHUNK_SIZE) as usize;
        let end = (start + CHUNK_SIZE as usize).min(content.len());
        let data = content[start..end].to_vec();
        let actions = self
            .machine
            .on_plaintext(&Frame::Data(data).encode().unwrap());
        let input = json!({"receive": {"type": "DATA", "source": source, "chunk": index, "length": end - start}});
        self.push(input, &actions);
    }

    fn records(&mut self, r: &OfferRecords) {
        let actions = self.machine.resolve_offer(r);
        let input = json!({"records": {
            "now_unix_ms": r.now_unix_ms,
            "landed": r.landed.as_ref().map(|l| json!({"size": l.size, "landed_name": l.landed_name})),
            "staged": r.staged.map(|s| json!({"size": s.size, "confirmed_chunks": s.confirmed_chunks})),
            "elsewhere": format!("{:?}", r.elsewhere).to_lowercase(),
            "free_bytes": r.free_bytes,
            "landed_full": r.landed_full,
        }});
        self.push(input, &actions);
    }

    fn landed(&mut self, outcome: Result<&str, LandingFailure>) {
        let actions = self.machine.landing_finished(outcome.map(str::to_string));
        let input = match outcome {
            Ok(name) => json!({"landing_finished": {"landed_name": name}}),
            Err(f) => json!({"landing_finished": {"failure": format!("{f:?}")}}),
        };
        self.push(input, &actions);
    }

    fn displaced(&mut self) {
        let actions = self.machine.displaced();
        self.push(json!("displaced"), &actions);
    }

    fn staging_failed(&mut self) {
        let actions = self.machine.staging_failed();
        self.push(json!("staging_failed"), &actions);
    }

    fn lost(&mut self) {
        let actions = self.machine.connection_lost();
        self.push(json!("connection_lost"), &actions);
    }

    fn done(self) -> Value {
        Value::Array(self.steps)
    }
}

fn records() -> OfferRecords {
    OfferRecords {
        now_unix_ms: NOW,
        landed: None,
        staged: None,
        elsewhere: Elsewhere::None,
        free_bytes: 1 << 40,
        landed_full: false,
    }
}

fn offer(n: u8, size: u64, name: &str) -> Frame {
    Frame::Offer(Offer {
        id: id(n),
        size,
        name: name.as_bytes().to_vec(),
        extras: Vec::new(),
    })
}

fn digest(content: &[u8]) -> Frame {
    Frame::Digest(*blake3::hash(content).as_bytes())
}

fn staged(size: u64, confirmed_chunks: u64) -> OfferRecords {
    OfferRecords {
        staged: Some(StagedRecord {
            size,
            confirmed_chunks,
        }),
        ..records()
    }
}

/// Session 1 of a resume: chunk 0 staged, then the connection is lost.
fn interrupted(n: u8, content: &[u8]) -> Value {
    let mut s = Session::new();
    s.receive(&offer(n, content.len() as u64, "report.bin"));
    s.records(&records());
    s.chunk("generated_file", content, 0);
    s.lost();
    s.done()
}

pub fn transcripts() -> Value {
    let original = file(FILE_SIZE, false);
    let changed = file(FILE_SIZE, true);
    let resized = file(FILE_SIZE + 1, false);
    let mut out = Vec::new();

    let mut s = Session::new();
    s.receive(&offer(1, FILE_SIZE, "report.bin"));
    s.records(&records());
    s.chunk("generated_file", &original, 0);
    s.chunk("generated_file", &original, 1);
    s.receive(&digest(&original));
    s.landed(Ok("report.bin"));
    s.receive(&Frame::Close);
    out.push(json!({"name": "whole transfer", "sessions": [s.done()]}));

    let mut s = Session::new();
    s.receive(&offer(2, 0, "empty.txt"));
    s.records(&records());
    s.receive(&digest(&[]));
    s.landed(Ok("empty.txt"));
    out.push(json!({"name": "zero-byte file", "sessions": [s.done()]}));

    let mut s = Session::new();
    s.receive(&offer(1, FILE_SIZE, "report.bin"));
    s.records(&OfferRecords {
        landed: Some(LandedRecord {
            size: FILE_SIZE,
            landed_name: "report.bin".to_string(),
            hash: *blake3::hash(&original).as_bytes(),
        }),
        ..records()
    });
    out.push(json!({"name": "duplicate offer", "sessions": [s.done()]}));

    let mut s = Session::new();
    s.receive(&offer(3, FILE_SIZE, "report.bin"));
    s.records(&records());
    s.chunk("generated_file", &original, 0);
    s.receive(&Frame::Abort {
        id: id(3),
        disposition: Disposition::Discard,
    });
    out.push(json!({"name": "abort", "sessions": [s.done()]}));

    let mut s = Session::new();
    s.receive(&offer(4, FILE_SIZE, "report.bin"));
    s.records(&staged(FILE_SIZE, 1));
    s.chunk("generated_file", &original, 1);
    s.receive(&digest(&original));
    s.landed(Ok("report.bin"));
    out.push(json!({"name": "resume across two sessions", "sessions": [interrupted(4, &original), s.done()]}));

    let mut s = Session::new();
    s.receive(&offer(5, FILE_SIZE, "report.bin"));
    s.records(&staged(FILE_SIZE, 1));
    s.chunk("changed_file", &changed, 1);
    s.receive(&digest(&changed));
    s.landed(Err(LandingFailure::HashMismatch));
    s.receive(&offer(5, FILE_SIZE, "report.bin"));
    s.records(&records());
    s.chunk("changed_file", &changed, 0);
    s.chunk("changed_file", &changed, 1);
    s.receive(&digest(&changed));
    s.landed(Ok("report.bin"));
    out.push(json!({"name": "resume of a changed file", "sessions": [interrupted(5, &original), s.done()]}));

    let mut s = Session::new();
    s.receive(&offer(6, FILE_SIZE + 1, "report.bin"));
    s.records(&staged(FILE_SIZE, 1));
    s.chunk("resized_file", &resized, 0);
    s.chunk("resized_file", &resized, 1);
    s.receive(&digest(&resized));
    s.landed(Ok("report.bin"));
    out.push(json!({"name": "size change restarts from chunk 0", "sessions": [interrupted(6, &original), s.done()]}));

    let mut first = Session::new();
    first.receive(&offer(7, FILE_SIZE, "report.bin"));
    first.records(&records());
    first.chunk("generated_file", &original, 0);
    let mut s = Session::new();
    s.receive(&offer(7, FILE_SIZE, "report.bin"));
    s.records(&OfferRecords {
        elsewhere: Elsewhere::Transferring,
        ..staged(FILE_SIZE, 1)
    });
    first.displaced();
    s.chunk("generated_file", &original, 1);
    s.receive(&digest(&original));
    s.landed(Ok("report.bin"));
    out.push(json!({
        "name": "displacement",
        "order": "session 2's records step returns Displace; the caller ends session 1 with displaced before it writes session 2's ACCEPT",
        "sessions": [first.done(), s.done()],
    }));

    let mut first = Session::new();
    first.receive(&offer(8, FILE_SIZE, "report.bin"));
    first.records(&records());
    first.chunk("generated_file", &original, 0);
    first.chunk("generated_file", &original, 1);
    first.staging_failed();
    let mut s = Session::new();
    s.receive(&offer(8, FILE_SIZE, "report.bin"));
    s.records(&staged(FILE_SIZE, 1));
    s.chunk("generated_file", &original, 1);
    s.receive(&digest(&original));
    s.landed(Ok("report.bin"));
    out.push(json!({
        "name": "staging failure mid-transfer",
        "order": "writing chunk 1 failed with chunk 0 confirmed; session 2 resumes from chunk 1",
        "sessions": [first.done(), s.done()],
    }));

    let mut s = Session::new();
    s.receive(&offer(9, FILE_SIZE, "report.bin"));
    s.records(&OfferRecords {
        landed_full: true,
        ..records()
    });
    out.push(json!({"name": "landed-record cap", "sessions": [s.done()]}));

    Value::Array(out)
}
