fn bad(psk: &Psk) {
    // ruleid: no-key-in-format
    info!("loaded {:?}", psk.as_bytes());
    // ruleid: no-key-in-format
    let shown = format!("key {}", psk.to_key_text());
    // ruleid: no-key-in-format
    warn!("{}", self.psk.to_key_line().as_str());
    // ruleid: no-key-in-format
    error!("{:x?}", key.0);
}

fn good(psk: &Psk, name: &str) {
    // ok: no-key-in-format
    info!("key fingerprint {}", psk.fingerprint());
    // ok: no-key-in-format
    info!("landed {}", name.as_bytes().len());
    // ok: no-key-in-format
    file.write_all(psk.to_key_line().as_bytes());
}

fn inline(psk: &Psk) {
    let key_text = psk.to_key_text();
    // ruleid: no-key-in-format
    println!("{key_text}");
    // ok: no-key-in-format
    println!("{psk:?}");
}
