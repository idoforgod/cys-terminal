"""Public-safe synthetic website and release inputs for row 33 tests."""
import hashlib
import json
from pathlib import Path

VERSION = "0.15.5"
PREVIOUS = "0.15.4"
SUFFIXES = ("_aarch64.dmg", "_x64.dmg", "_x64-setup.exe", "_x64-setup.zip")
VERSIONED = ("_aarch64.dmg", "_x64.dmg", "_x64-setup.exe", "_x64-setup.exe.sig", "_x64-setup.zip")
COMMON = (
    "cys_aarch64.app.tar.gz", "cys_aarch64.app.tar.gz.sig",
    "cys_x64.app.tar.gz", "cys_x64.app.tar.gz.sig",
    "pack.tar.gz", "pack-manifest.json.minisig", "pack-manifest.json", "latest.json",
)
HOME_JS = b"/* Synthetic module, no external inputs. */\n"
# This guide URL is the already-tracked public contract in download_page_advisory.py.
GUIDE = ("https://cream-shaker-d8a.notion.site/"
         "AI-cysJavis-1d7e43a115c8832b8bb881f81f7e7411")
MARKER = 'data-cys-release-marker="windows-defender-guidance-v2"'
VER_SLOT = "{{cys:VER}}"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def js_token():
    return sha(HOME_JS)[:8]


def templates():
    buttons = []
    for slot, suffix, arch in (
        ("mac-arm", "_aarch64.dmg", "Apple Silicon"),
        ("mac-x64", "_x64.dmg", "Intel"),
        ("win-x64", "_x64-setup.exe", None),
    ):
        name = "cys_" + VER_SLOT + suffix
        size = "{{cys:SIZE:" + suffix + "}}"
        label = f'<span class="dl-btn__arch">{arch}</span>' if arch else ""
        buttons.append(
            f'<a class="dl-btn" data-dl="{slot}" href="/downloads/{name}">{label}'
            f'<span class="dl-btn__meta">{name} · {size}MB</span></a>'
        )
    zip_name = "cys_" + VER_SLOT + "_x64-setup.zip"
    zip_size = "{{cys:SIZE:_x64-setup.zip}}"
    index = (
        '<!doctype html><html><body><p class="dl-hero__winnote">Windows Defender guidance</p>'
        f'<p>Fixture version {VER_SLOT}</p>' + "".join(buttons)
        + f'<a class="dl-btn dl-btn--ext" href="{GUIDE}" target="_blank" rel="noopener noreferrer">'
        '<span class="dl-btn__label">Fixture guide</span></a>'
        f"<script>const download = '/downloads/{zip_name}'; const meta = '{zip_name} · {zip_size}MB';</script>"
        f'<script src="js/home.js?v={js_token()}" defer></script></body></html>\n'
    )
    links = []
    for suffix in SUFFIXES:
        name = "cys_" + VER_SLOT + suffix
        arch = {"_aarch64.dmg": " Apple Silicon", "_x64.dmg": " Intel"}.get(suffix, "")
        links.append(f'<li><a href="/downloads/{name}">{name}</a>{arch}</li>')
    downloads = (
        f'<!doctype html><html><body><section {MARKER}>Defender</section>'
        + f'<p>Fixture {VER_SLOT}</p>' * 4 + "".join(links) + "</body></html>\n"
    )
    return {"index.html": index.encode(), "downloads/index.html": downloads.encode()}


def profiles(checker, skeletons):
    return {
        rel: profile._replace(skeleton_sha256=sha(skeletons[rel]), js_pins={"./js/home.js": sha(HOME_JS)}
                             if rel == "index.html" else {})
        for rel, profile in checker.PROFILES.items()
    }


def write_skeletons(root, checker, values=None):
    values = templates() if values is None else values
    for rel, profile in checker.PROFILES.items():
        (root / profile.skeleton_name).write_bytes(values[rel])
    return values


def render_witness(skeleton, version, sizes):
    """Independent fixture rendering, kept separate from the tool exercising the slots."""
    b = skeleton.replace(VER_SLOT.encode(), version.encode())
    for suffix, size in sizes.items():
        token = ("{{cys:SIZE:" + suffix + "}}").encode()
        b = b.replace(token, str(size // 1048576).encode())
    return b


def assets(root, version):
    names = [f"cys_{version}{suffix}" for suffix in VERSIONED] + list(COMMON)
    for name in names:
        (root / name).write_bytes(f"synthetic {version} {name}\n".encode())
    pack = (root / "pack.tar.gz").read_bytes()
    (root / "pack-manifest.json").write_text(json.dumps({"digest": sha(pack)}))
    (root / "latest.json").write_text(json.dumps({"version": version, "platforms": {
        "darwin-aarch64": {"url": f"https://example.invalid/releases/download/v{version}/asset"}
    }}))
    sums = "".join(f"{sha((root / name).read_bytes())}  {name}\n" for name in sorted(names)).encode()
    (root / "SHA256SUMS.txt").write_bytes(sums)
    sizes = {suffix: (root / f"cys_{version}{suffix}").stat().st_size for suffix in SUFFIXES}
    return sums, sizes
