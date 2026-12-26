"""Refresh the checked-in notices. Only maintainers need Python 3.11+ and network access."""

from hashlib import sha256
from html import unescape
import json
from pathlib import Path
import re
import subprocess
import sys
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
TARGETS = ("aarch64-apple-darwin", "x86_64-pc-windows-msvc")
OUTPUT = ROOT / "THIRD_PARTY_NOTICES.txt"


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8").strip()


def dependencies():
    """Union both release graphs, including build dependencies but not dev-only edges."""
    crates = {}
    for target in TARGETS:
        meta = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1",
                              "--filter-platform", target))
        graph = meta["resolve"]
        nodes = {n["id"]: n for n in graph["nodes"]}
        seen = set()
        todo = [graph["root"]]
        while todo:
            current = todo.pop()
            if current in seen:
                continue
            seen.add(current)
            for dep in nodes[current]["deps"]:
                if any(k["kind"] != "dev" for k in dep["dep_kinds"]):
                    todo.append(dep["pkg"])
        for p in meta["packages"]:
            if p["id"] in seen and p["id"] not in meta["workspace_members"]:
                if p["source"] != "registry+https://github.com/rust-lang/crates.io-index":
                    raise ValueError(f"Review non-registry dependency {p['name']}")
                crates[p["name"], p["version"]] = p
    return crates


def fetch(url, digest):
    """Some crates omit upstream license files. Never accept a silent change."""
    with urlopen(url, timeout=30) as response:
        data = response.read()
    if sha256(data).hexdigest() != digest:
        raise ValueError(f"Review changed terms at {url}")
    return data.decode("utf-8")


def supplements():
    raw = "https://raw.githubusercontent.com/"
    objc = raw + "madsmtm/objc2/"
    # Debian records the authors and upstream MIT text omitted from seahash 4.1.0.
    deb = fetch("https://metadata.ftp-master.debian.org/changelogs/main/r/rust-seahash/rust-seahash_4.1.0-1_copyright",
                "268296361f3ec03e3dfb8a893c35318226119c818f5e8b7866d209e24beda60f")
    seahash = deb.split("Files: debian/")[0] + "License: MIT\n" + deb.rsplit("License: MIT\n", 1)[1]
    return {
        "apache": fetch("https://www.apache.org/licenses/LICENSE-2.0.txt",
                        "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"),
        "objc": fetch(objc + "4fc083f1c6d6784577e38b0ee8dbd344481e2fd2/LICENSE.txt",
                      "e353f37b12aefbb9f9b29490e837cfee05d9bda70804b3562839a3285c1df1e5"),
        "objc_info": fetch(objc + "d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md",
                           "7f976f7e9cb2d87df7230606feb932c3f21ac0e664045a775b600046ff850c54"),
        "taffy": fetch(raw + "DioxusLabs/taffy/d0ab9cf7344d702d2d24774d31e5237bde989c14/LICENSE",
                       "f97daf1a0124413dccf399a4e6626b4b74acd05282f80b6d64ac82225650b77a"),
        "seahash": seahash,
    }


def crate_notices(p, extra):
    folder = Path(p["manifest_path"]).parent
    # Keep compound terms (rqrr, unicode-ident), attribution and patent files.
    files = sorted(f for f in folder.iterdir() if f.is_file() and re.match(
        r"(?i)^(licen[cs]e|copying|copyright|notice|patents|authors|unlicense)([-._]|$)", f.name))
    if p["name"] == "regex-syntax":
        files.append(folder / "src/unicode_tables/LICENSE-UNICODE")
    # rav1e 0.8.1 ships the patent grant with Windows smart quotes.
    texts = [f.read_text("cp1252" if (p["name"], f.name) == ("rav1e", "PATENTS") else "utf-8")
             for f in files]
    if p["repository"] == "https://github.com/madsmtm/objc2":
        texts.extend([extra["objc"], extra["objc_info"]])
    if p["name"] in {"seahash", "taffy"}:
        texts.append(extra[p["name"]])
    if "Apache-2.0" in p["license"]:
        # Some dual-licensed crates publish no license text in the .crate archive.
        texts.append(extra["apache"])
    if not texts:
        raise ValueError(f"Missing notices for {p['id']}")
    return texts


def plain(block):
    return unescape(re.sub(r"<[^>]*>", "", block)).strip()


def rust_notices(refs):
    """Keep the toolchain's in-tree notices and deduplicate its external texts."""
    sysroot = Path(run("rustc", "--print", "sysroot"))
    doc = (sysroot / "share/doc/rust/COPYRIGHT-library.html").read_text("utf-8")
    intro, *crates = doc.split("<h3>")
    if not crates or '<h2 id="in-tree-files">' not in intro:
        raise ValueError("Review Rust standard library copyright format")
    intro = intro[intro.index('<h2 id="short-version">'):]
    yield re.sub(r"\n\s*\n", "\n", plain(intro))
    count = 0
    for entry in crates:
        info = plain(entry.split("<details>")[0])
        texts = re.findall(r"<pre>(.*?)</pre>", entry, re.S)
        count += len(texts)
        labels = refs(unescape(t) for t in texts)
        yield " ".join(info.split() + labels.split())
    if not count or count != doc.count("<pre"):
        raise ValueError("Review Rust dependency notices")


def generate():
    texts = {}

    def refs(items):
        ids = []
        for source in items:
            text = "\n".join(line.rstrip() for line in source.strip().splitlines())
            if not text:
                raise ValueError("Empty license text")
            ids.append(texts.setdefault(text, len(texts) + 1))
        return " ".join(f"[{i}]" for i in dict.fromkeys(ids))

    extra = supplements()
    yield """SnapRust 第三方许可与版权声明
Third-party licenses and notices

本清单合并 Windows x64 和 macOS Apple 芯片的依赖，含构建工具。
部分组件只用于特定平台或构建阶段。方括号对应文末的原文编号。
各组件保留上游许可。双重许可的选项按上游条款适用。
下列 Rust 包可按名称和版本在 https://crates.io 下载。
未改动的 MPL-2.0 组件源码可按 MPL-2.0 条款从各自的链接获取。

Cargo dependencies
"""
    for (name, version), p in sorted(dependencies().items()):
        yield f"{name} {version} | {p['license']} | {refs(crate_notices(p, extra))}"
        if "MPL-2.0" in p["license"]:
            yield f"  https://crates.io/api/v1/crates/{name}/{version}/download"
    yield "\nRust standard library — " + run("rustc", "--version") + "\n"
    yield from rust_notices(refs)
    yield "\nLicense texts and notices"
    for text, i in texts.items():
        yield f"\n[{i}]\n{text}"


if __name__ == "__main__":
    content = "\n".join(generate()) + "\n"
    if sys.argv[1:] == ["--check"]:
        if content != OUTPUT.read_text("utf-8"):
            sys.exit("Review and regenerate THIRD_PARTY_NOTICES.txt")
    elif not sys.argv[1:]:
        OUTPUT.write_text(content, encoding="utf-8", newline="\n")
    else:
        sys.exit("Usage: third-party-notices.py [--check]")
