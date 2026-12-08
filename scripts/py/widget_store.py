"""A widget store file (`widget_data.json`, Android group prefs values) for the e2e scripts.

Stored values are envelopes `{"n": <UTF-8 byte length>, "z": "<base64 of raw deflate>"}`
(ADR 0015); a value that is not envelope-shaped is legacy plain text. `load` gives every value
as plain text, `save` writes every value as an envelope.
"""
import base64
import json
import zlib

MAX_STORED_VALUE_BYTES = 4 * 1024 * 1024


def text(stored, limit=MAX_STORED_VALUE_BYTES):
    """The plain text of a stored value; ValueError for a broken envelope."""
    if not stored.lstrip().startswith("{"):
        return stored
    try:
        v = json.loads(stored)
    except ValueError:
        return stored
    if not isinstance(v, dict) or set(v) != {"n", "z"}:
        return stored
    n, z = v["n"], v["z"]
    if type(n) is not int or not 0 <= n <= limit or not isinstance(z, str):
        raise ValueError("broken envelope: " + stored[:80])
    d = zlib.decompressobj(-15)
    try:
        out = d.decompress(base64.b64decode(z, validate=True), n + 1)
    except zlib.error as e:
        raise ValueError("broken envelope: " + stored[:80]) from e
    if len(out) != n or not d.eof:
        raise ValueError("broken envelope: " + stored[:80])
    return out.decode("utf-8")


def envelope(plain):
    raw = plain.encode("utf-8")
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    z = base64.b64encode(c.compress(raw) + c.flush()).decode("ascii")
    return '{"n":%d,"z":"%s"}' % (len(raw), z)


def load(path):
    with open(path, encoding="utf-8-sig") as f:
        return {k: text(v) for k, v in json.load(f).items()}


def save(path, m):
    with open(path, "w") as f:
        json.dump({k: envelope(v) for k, v in m.items()}, f, sort_keys=True)


if __name__ == "__main__":
    # Self-check against the shared vectors (run from the repo root).
    vectors = json.load(open("tests/fixtures/codec/vectors.json"))
    for case in vectors["cases"]:
        want = case.get("text")
        if want is None and "repeat" in case:
            want = case["repeat"]["s"] * case["repeat"]["n"]
        try:
            got = text(case["stored"])
        except ValueError:
            assert case["store"] == "error", case["name"]
        else:
            assert case["store"] != "error" and got == want, case["name"]
        if "plain" in case:
            assert text(envelope(case["plain"])) == case["plain"], case["name"]
    print("ok", len(vectors["cases"]))
