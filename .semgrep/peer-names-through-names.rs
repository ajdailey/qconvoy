fn bad(dir: &Path, t: &Transfer, offer: Offer) {
    let raw = String::from_utf8_lossy(&t.offered_name).into_owned();
    // ruleid: peer-names-through-names
    let target = dir.join(&raw);
    // ruleid: peer-names-through-names
    std::fs::write(String::from_utf8_lossy(&offer.name).as_ref(), b"");
}

fn good(dir: &Path, t: &Transfer, offer: Offer) -> Result<(), Reason> {
    let landed = landed_name(&t.offered_name)?;
    // ok: peer-names-through-names
    let target = dir.join(candidate(&landed, 1));
    let record = hex::encode(&offer.name);
    // ok: peer-names-through-names
    let path = dir.join(record);
    Ok(())
}
