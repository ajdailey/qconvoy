fn bad(path: &Path) -> io::Result<()> {
    // ruleid: core-files-through-durable
    let f = File::create(path)?;
    // ruleid: core-files-through-durable
    std::fs::write(path, b"x")?;
    // ruleid: core-files-through-durable
    let g = OpenOptions::new().write(true).create(true).open(path)?;
    // ruleid: core-files-through-durable
    fs::hard_link(path, path)?;
    Ok(())
}

fn good(path: &Path) -> io::Result<()> {
    // ok: core-files-through-durable
    let f = crate::durable::open_or_create(path)?;
    // ok: core-files-through-durable
    let g = File::open(path)?;
    Ok(())
}
