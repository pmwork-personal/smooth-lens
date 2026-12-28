"""Puts the name of this version where Arke has its own: `python tools/name.py`, and back with `--back`.

Before merging a new Arke: `--back`, commit, merge, run it again, commit. So the many lines that only
differ by a file name don't get in the way. What is changed by hand is listed in SMOOTH.md."""
import re, pathlib, subprocess, sys
root = pathlib.Path(__file__).resolve().parent.parent
back = "--back" in sys.argv
def write(path, text):
    if text != path.read_bytes().decode("utf-8"):
        path.write_bytes(text.encode("utf-8"))

# File names in the code. None of these is in Arke's own sources.
FILES = [("arke-indexd.exe", "lens-indexd.exe"), ("arke.exe", "lens.exe"), ("arke.log", "lens.log"), ("arke.old.log", "lens.old.log"),
         ("arke-test.exe", "lens-test.exe"), ("arke-portable.exe", "lens-portable.exe"), ("Arke.exe", "Lens.exe"), ("Arke.EXE", "Lens.EXE")]
listed = subprocess.run(["git", "ls-files", "crates/*.rs"], cwd=root, capture_output=True, text=True, check=True).stdout.split()
for f in listed:
    if "/linux" in f or "/web/" in f or f == "crates/app/name.rs":
        continue
    path = root / f
    text = path.read_bytes().decode("utf-8")
    for a, b in FILES:
        text = text.replace(b, a) if back else text.replace(a, b)
    # Names of downloads.
    was, now = ("lens", "arke") if back else ("arke", "lens")
    text = re.sub(was + r"-(?=\d|\{version)", now + "-", text)
    write(path, text)

def arkes(f):
    """A file as the last merge of Arke has it."""
    last = subprocess.run(["git", "log", "--format=%H", "-1", "--grep=^Arke [0-9]"], cwd=root, capture_output=True, text=True, check=True).stdout.strip()
    return subprocess.run(["git", "show", f"{last}:{f}"], cwd=root, capture_output=True, check=True).stdout

# The installer and the release tool: made anew from Arke's each time, so changes by hand belong here.
INSTALLER = [("Koimsurai.Arke", "SmoothGlass.Lens"), ("github.com/Koimsurai/Arke", "github.com/pmwork-personal/smooth-lens"),
             ("3593FF9D-559F-4CAF-98F5-21A310C846D4", "366393E5-9F7D-4DD6-B006-590500C44CC0"),
             ("8F3B6C21-4E7A-4D2B-9C5E-A1D04F7E3340", "81363545-2FB7-4108-BBFF-5D9FBBCBA01A"),
             ("AppPublisher=Arke contributors", "AppPublisher=Smooth Glass"), ("DefaultDirName={autopf}\\Arke", "DefaultDirName={autopf}\\Smooth Lens"),
             ("{localappdata}\\Arke", "{localappdata}\\Smooth Lens"), ("Programs\\Arke", "Programs\\Smooth Lens"), ("\\arke\\updates\\", "\\smooth lens\\updates\\"),
             ("installer\\arke.iss", "installer\\ARKE.iss"), ("arke.exe", "lens.exe"), ("arke-", "lens-"), ("brand\\arke.ico", "brand\\lens.ico"),
             ("`arke ", "`lens "), ("d'Arke", "de Arke"), ("An Arke", "A Arke"), ("an Arke", "a Arke"), ("Arke", "Lens"), ("installer\\ARKE.iss", "installer\\arke.iss")]
def installer(text):
    for a, b in INSTALLER:
        assert a in text, a
        text = text.replace(a, b)
    return text
def release_tool(text):
    text = re.sub(r"\barke(?=-\{|\{|-\d|-<|-setup|-arm64|-linux|\.exe|\.tar)", "lens", text)
    for a, b in [('"--bin",\n        "arke",', '"--bin",\n        "lens",'), ('.join("arke");', '.join("lens");')]:
        assert text.count(a) == 1, a
        text = text.replace(a, b)
    # A release waits as a draft until somebody has looked at it.
    i, j = text.index("    let published = api("), text.index("fn curl(args: &[&str])")
    text = text[:i] + """    // Whoever makes the release looks at it first, and then publishes it on its page.
    println!("{tag} is ready, as a draft");
    Ok(())
}

""" + text[j:]
    # install.sh is Arke's for Linux, and would install Arke. Lens is for Windows.
    i, j = text.index("    // In every release, Linux files or not: `releases/latest"), text.index("    found.push(script);\n    Ok(found)\n")
    text = text[:i] + text[j + len("    found.push(script);\n"):]
    for a, b in [(", and install.sh (the repo's when there are none).", ", without install.sh, which would install Arke."),
                 ("left in dist/, and install.sh.\n", "left in dist/, and never install.sh.\n"),
                 ("fn prebuilt_linux_files_are_published_with_install_sh()", "fn prebuilt_linux_files_are_published_without_install_sh()"),
                 ('                "lens-0.13.0-linux-x86_64.pkg.tar.zst",\n                "install.sh",\n', '                "lens-0.13.0-linux-x86_64.pkg.tar.zst",\n')]:
        assert text.count(a) == 1, a
        text = text.replace(a, b)
    i, j = text.index("        // A release for Windows alone still has install.sh"), text.index('        for name in linux_names("0.13.0", LINUX_ARCHES[0])')
    text = text[:i] + """        // A release for Windows alone has nothing for Linux.
        assert!(prebuilt_linux(dir.path(), "0.13.0").unwrap().is_empty());
        assert!(!dir.path().join(INSTALL_SCRIPT).exists());
""" + text[j:]
    # Only for x64: without the column for ARM64.
    a = 'format!("{}\\n\\n{notes}", download_table(repo, version, linux))'
    assert text.count(a) == 1 and text.count('"name": format!("Arke {version}")') == 1
    return text.replace('"name": format!("Arke {version}")', '"name": format!("Lens {version}")').replace(a, """let table: Vec<String> = download_table(repo, version, linux)
        .lines()
        .map(|row| {
            let cells: Vec<&str> = row.split(" | ").take(2).collect();
            format!("{} |", cells.join(" | "))
        })
        .collect();
    format!(
        "{}\\n\\nMade by GitHub from the code on this page. Windows warns at the first start, as the files \\
         are not signed with a certificate.\\n\\n{notes}",
        table.join("\\n")
    )""")
for f, change in (("installer/arke.iss", installer), ("tools/xtask/src/main.rs", release_tool)):
    data = arkes(f)
    if not back:
        crlf = b"\r\n" in data
        text = change(data.decode("utf-8").replace("\r\n", "\n"))
        data = (text.replace("\n", "\r\n") if crlf else text).encode("utf-8")
    (root / f).write_bytes(data)

# The few texts of two crates, by the rules of crates/app/name.rs.
FIRST = {"en": [("an Arke", "a Arke")],
         "fr": [("d'Arke", "de Arke"), ("qu'Arke", "que Arke"), ("l'Arke", "le Arke")],
         "it": [("ad Arke", "a Arke"), ("d'Arke", "di Arke")]}
for f in ("crates/core/locales/core.yml", "crates/remote/locales/remote.yml"):
    if back:
        # The words before the name can't be told from it.
        (root / f).write_bytes(arkes(f))
        continue
    out = []
    for line in (root / f).read_bytes().decode("utf-8").splitlines(keepends=True):
        m = re.match(r"\s+([A-Za-z-]+): ", line)
        if m:
            for a, b in FIRST.get(m[1], []):
                line = line.replace(a, b)
            line = re.sub(r"(?<![\\/])Arke", "Lens", line)
        out.append(line)
    write(root / f, "".join(out))
