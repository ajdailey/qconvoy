// ruleid: gui-no-io
use std::fs;

fn bad(path: &Path) {
    // ruleid: gui-no-io
    let text = std::fs::read_to_string(path);
    // ruleid: gui-no-io
    let stream = TcpStream::connect("peer.invalid:7655");
    // ruleid: gui-no-io
    let key = qconvoy_core::keyfile::read_key_file(path);
}

fn good(controller: &Controller, path: &Path) {
    // ok: gui-no-io
    controller.open(path.to_path_buf());
}
