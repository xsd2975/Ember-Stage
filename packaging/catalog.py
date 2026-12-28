"""Refresh the link-only catalog from Nord download metadata. No instrument data is embedded."""
import csv
from pathlib import Path
import sys
from urllib.parse import urlparse

root = Path(sys.argv[1])
site = "https://www.nordkeyboards.com"
def rows(name):
    with (root / name).open(encoding="utf-8-sig", newline="") as f:
        yield from csv.DictReader(f)

sizes = {
    "Mr Klynik": 1340891538, "Danny Lopez": 708172466, "Brandon Coleman": 1132884984,
    "Bryn Bliska": 1342839535, "Sean Alexander": 1169620245, "Markus Jägerstedt": 1098192222,
    "Michael Bereal": 1155332545, "Christian Almiron": 707435268, "Filipe Martins": 728583300,
}
items = []
def add(section, name, group, size, path, digest, url, page, instruments=0):
    for link in (url, page):
        u = urlparse(link)
        assert u.scheme == "https" and u.netloc in ("www.nordkeyboards.com", "assets.nordkeyboards.com")
    assert not Path(path).is_absolute() and ".." not in Path(path).parts
    fields = [section, name, group, str(size), path.replace("\\", "/"), digest, url, page, str(instruments)]
    assert not any(set(s) & set("\n\r\t") for s in fields)
    items.append("\t".join(fields))

for r in rows("index.csv"):
    piano = r["library"] == "Piano Library"
    name = Path(r["path"].replace("\\", "/")).stem
    add("pianos" if piano else "samples", name, r["category"], r["bytes"], r["path"], r["sha256"],
        site + r["url"], site + "/sounds/" + ("piano" if piano else "sample") + "-library/")
links = {x["bundle"]: x["url"] for x in rows("signature-index.csv")}
for b in rows("signature-banks.csv"):
    name = b["name"]
    display = name.replace(" Signature Sound Bank", "").replace(" Sound Bank", "")
    add("banks", display, b["programs"], sizes[display], "Artist Programs/" + name, "",
        links[name], site + b["source"], int(b["piano"]) + int(b["samples"]))
for r in rows("bundles.csv"):
    name = Path(r["name"]).stem
    key, count, instruments = {"EP Classics": (2360, "64", 14), "Lo-Fi Collection": (2353, "32", 51)}[name]
    add("banks", name, count, r["bytes"], "Artist Programs/Sound Collection - " + name, r["sha256"],
        site + f"/wt/api/main/v1/download/sample_instruments/20/collection/{key}/",
        site + "/sounds/sound-collections/" + name.lower().replace(" ", "-") + "/", instruments)
assert len(set(items)) == 703
Path(__file__).with_name("Catalog.tsv").write_text("\n".join(sorted(items)) + "\n", encoding="utf-8")
