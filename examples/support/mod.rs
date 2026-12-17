//! Always allocate a private fresh trial. No user destination is accepted.
use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn new_world(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let mut parent = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
    for name in ["test", "runs", name] {
        parent.push(name);
        match fs::create_dir(&parent) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
        let metadata = parent.symlink_metadata()?;
        if !metadata.is_dir() || metadata.is_symlink() || parent.canonicalize()? != parent {
            return Err(format!("expected an ordinary directory at {}", parent.display()).into());
        }
    }

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let trial = parent.join(format!("run-{stamp}-{}", std::process::id()));
    fs::create_dir(&trial)?;
    let world = trial.join("world");
    fs::create_dir(&world)?;
    Ok(world)
}
