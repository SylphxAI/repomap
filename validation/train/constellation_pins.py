"""Public training-only release commits. See CONSTELLATION_PINS.md for provenance."""

# GitHub repository, peeled commit, source suffixes including test files.
PINS = (
    ("Textualize/textual", "f725d5ff2ddcb082945399c932fed5594a54b41a", "py"),
    ("bokeh/bokeh", "bad2304834fd7684bab4f94e52bdf2ce204e0005", "py"),
    ("clap-rs/clap", "3716f9f4289594b43abec42b2538efd1a90ff897", "rs"),
    ("dask/dask", "87a177d866521a573f7a147cbee4dec7235f88f4", "py"),
    ("gohugoio/hugo", "10da2bd765d227761641f94d713d094e88b920ae", "go"),
    ("ibis-project/ibis", "acfb4ff51a8149985f886ac67ed1eebaf416a936", "py"),
    ("networkx/networkx", "4fa222d2fb157e1b7f8c753c9f92e5907d1ddeb4", "py"),
    ("optuna/optuna", "074258755068946df81c605898854cd0d67abbbe", "py"),
    ("pola-rs/polars", "ee0903b7d8cf4ddfa2a2f342d9ab44dea6e67399", "py"),
    ("pygments/pygments", "cfca62e6e95136e48a255e8cbffb0bbe1d98456c", "py"),
    ("recharts/recharts", "989f8a1fbb217c8ae0666f5edeb61725a3d8f6a3", "ts,tsx"),
    ("scikit-image/scikit-image", "e8a42ba85aaf5fd9322ef9ca51bc21063b22fcae", "py"),
    ("typst/typst", "8ace67d942a4b8c6b9d95b73b3a39f5d0259c7b2", "rs"),
    ("vega/altair", "b2ff8ce53b35e1f85ef02644d926ba1e39673fb9", "py"),
)


def test_pins():
    """Offline inventory and public owner checks; no project histories required."""
    import hashlib
    import json
    import re
    from unittest.mock import patch

    import subject_dev
    from python_dev.panel import ROOTS

    assert 12 <= len(PINS) <= 18
    assert sum(ext == "py" for _, _, ext in PINS) >= 8
    assert all(re.fullmatch(r"[a-z]+(,[a-z]+)*", ext) for _, _, ext in PINS)
    owners = {repo.split("/")[0].casefold() for repo, _, _ in PINS}
    assert owners.isdisjoint(repo.split("/")[0].casefold() for repo in ROOTS)
    with patch.object(subject_dev, "PINS", subject_dev.PINS + PINS):
        subject_dev.check_pins()
    packed = json.dumps(PINS, separators=(",", ":")).encode()
    assert hashlib.sha256(packed).hexdigest() == (
        "69426bb7a58a5a9735299ab0ccf473b20a7c49393fc195b27e9dda2274158088"
    )


if __name__ == "__main__":
    test_pins()
