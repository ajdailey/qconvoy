// ruleid: gui-no-io
use std::fs;

fn bad(path: &Path) {
    // ruleid: gui-no-io
    let text = std::fs::read_to_string(path);
    // ruleid: gui-no-io
    let stream = TcpStream::connect("peer.invalid:7655");
    // ruleid: gui-no-io
    let key = qconvoy_core::keyfile::read_key_file(path);
    // ruleid: gui-no-io
    let child = std::process::Command::new("xdg-open");
    // ruleid: gui-no-io
    let bytes = gio::File::for_path(path).load_contents(gio::Cancellable::NONE);
    // ruleid: gui-no-io
    let text = glib::file_get_contents(path);
    // ruleid: gui-no-io
    let handle = unsafe { CreateFileW(&name, GENERIC_READ.0, FILE_SHARE_READ, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) };
    // ruleid: gui-no-io
    let read = unsafe { ReadFile(handle, Some(&mut buf), None, None) };
    // ruleid: gui-no-io
    let net = unsafe { WSAStartup(0x202, &mut data) };
}

fn good(controller: &Controller, path: &Path) {
    // ok: gui-no-io
    controller.open(path.to_path_buf());
    // ok: gui-no-io
    gtk4::FileLauncher::new(Some(&gio::File::for_path(path)));
    // ok: gui-no-io
    let chosen = shell::choose(owner, title, Pick::Open, None);
}
