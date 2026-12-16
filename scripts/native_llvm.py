"""Turn the LLVM bitcode (LTO) archives of the official macOS package into native code, once.

The official package ships `lib*.a` full of bitcode, so the linker recompiles LLVM on every
link, which takes minutes. usage: python3 scripts/native_llvm.py SOURCE TARGET
"""
import concurrent.futures, os, pathlib, shutil, subprocess, sys, tempfile

BITCODE = (b"\xde\xc0\x17\x0b", b"BC\xc0\xde")


def members(path):
    """(name, data) of each file in a BSD or GNU archive; repeated names are kept."""
    data = path.read_bytes()
    assert data[:8] == b"!<arch>\n", f"{path}: not an archive"
    at, names = 8, b""
    while at + 60 <= len(data):
        head = data[at:at + 60]
        name, size = head[:16].decode().strip(), int(head[48:58])
        body = data[at + 60:at + 60 + size]
        at += 60 + size + size % 2
        if name.startswith("#1/"):
            n = int(name[3:])
            name, body = body[:n].rstrip(b"\0").decode(), body[n:]
        elif name == "//":
            names = body
            continue
        elif name.startswith("/") and name[1:].isdigit():
            name = names[int(name[1:]):].split(b"\n")[0].decode().rstrip("/")
        if name.startswith("__.SYMDEF") or name in ("/", "/SYM64/"):
            continue
        yield name.rstrip("/"), body


def compile_one(job):
    source, target = job
    command = ["clang", "-x", "ir", "-O2", "-c", "-Wno-override-module", "-mmacosx-version-min=10.13", source, "-o", target]
    r = subprocess.run(command, capture_output=True, text=True)
    if r.returncode:
        raise SystemExit(f"{source}: {r.stderr}")


def main(source, target):
    if target.exists():
        raise SystemExit(f"{target} already exists")
    partial = target.with_name(target.name + ".partial")
    shutil.rmtree(partial, ignore_errors=True)
    shutil.copytree(source, partial, symlinks=True, ignore=shutil.ignore_patterns("lib*.a"))
    archives = sorted((source / "lib").glob("lib*.a"))
    with tempfile.TemporaryDirectory() as tmp, concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        jobs, contents = [], {}
        for archive in archives:
            files = contents[archive.name] = []
            for i, (name, body) in enumerate(members(archive)):
                folder = pathlib.Path(tmp, archive.stem, str(i))  # one folder each: names can repeat
                folder.mkdir(parents=True)
                out = folder / pathlib.Path(name).name
                files.append(str(out))
                if body[:4] in BITCODE:
                    bitcode = folder / "input.bc"
                    bitcode.write_bytes(body)
                    jobs.append((str(bitcode), str(out)))
                else:
                    out.write_bytes(body)
        print(f"{len(archives)} archives, {len(jobs)} bitcode files", flush=True)
        list(pool.map(compile_one, jobs))
        for name, files in contents.items():
            listing = pathlib.Path(tmp, "files.txt")
            listing.write_text("\n".join(files) + "\n")
            subprocess.run(["libtool", "-static", "-no_warning_for_no_symbols", "-o", str(partial / "lib" / name), "-filelist", str(listing)], check=True)
    partial.rename(target)


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]))
