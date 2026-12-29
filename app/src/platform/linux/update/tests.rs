use super::*;

/// An archive like the real one, whose program is this script.
fn archive(at: &Path, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = at.join("acomusic-9.9.9-linux-x86_64/bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("acomusic"), script).unwrap();
    fs::set_permissions(bin.join("acomusic"), fs::Permissions::from_mode(0o755)).unwrap();
    let file = at.join("new.tar.gz");
    run(Command::new("tar").arg("-C").arg(at).arg("-czf").arg(&file).arg("acomusic-9.9.9-linux-x86_64")).unwrap();
    file
}

#[test]
fn a_new_program_takes_the_place_of_one_that_runs() {
    let at = std::env::temp_dir().join(format!("acomusic-swap-{}", std::process::id()));
    fs::create_dir_all(at.join("bin")).unwrap();
    let place = at.join("bin/my-music");
    let whole = archive(&at, "#!/bin/sh\necho new\n");
    fs::copy("/bin/sh", &place).unwrap();
    // Waits for words that never come.
    let mut old = Command::new(&place).args(["-c", "read x"]).stdin(Stdio::piped()).spawn().unwrap();
    put(&whole, &place).unwrap();
    assert!(old.try_wait().unwrap().is_none(), "the old one goes on");
    old.kill().unwrap();
    old.wait().unwrap();
    assert_eq!(fs::read_to_string(&place).unwrap(), "#!/bin/sh\necho new\n");

    // One that doesn't start here, and one that isn't an archive.
    let broken = archive(&at, "#!/bin/sh\nexit 1\n");
    fs::write(at.join("cut.tar.gz"), &fs::read(&whole).unwrap()[..40]).unwrap();
    for file in [broken, at.join("cut.tar.gz")] {
        assert!(put(&file, &place).is_err());
        assert_eq!(fs::read_to_string(&place).unwrap(), "#!/bin/sh\necho new\n");
        assert_eq!(fs::read_dir(at.join("bin")).unwrap().count(), 1, "nothing is left behind");
    }
    fs::remove_dir_all(at).unwrap();
}
