"""Vyrobí model/slovnik.gz: česká slova se všemi tvary a anglickými významy.

Zdroj: https://kaikki.org/dictionary/Czech/kaikki.org-dictionary-Czech.jsonl.gz (Wikislovník,
CC BY-SA). Použití: python -X utf8 -I mereni/slovnik.py stažený.jsonl.gz model/slovnik.gz
"""
import collections
import gzip
import json
import re
import sys

POS = {"noun": "n", "adj": "a", "verb": "v", "name": "j", "adv": "p", "num": "p"}
NAMES = re.compile(r"surname|given name|equivalent to|male name|female name")
SKIP = {"obsolete", "archaic", "vulgar", "table-tags", "inflection-template"}
OF = re.compile(r"^(?:.*\b)?(?:diminutive|augmentative|alternative form|synonym|alternative spelling|female equivalent) of (\S+?)[\s,.;:]*(?:\(.*)?$")


def short(gloss):
    """Význam bez dlouhých výkladů, závorka zůstane jen krátká."""
    gloss = re.sub(r"\(([^)]{45,})\)", "", gloss)
    gloss = re.sub(r"\s+", " ", gloss).strip(" .;,")
    return gloss if len(gloss) <= 90 else ""


words = collections.OrderedDict()
for line in gzip.open(sys.argv[1], "rt", encoding="utf8"):
    entry = json.loads(line)
    word, kind = entry["word"], POS.get(entry["pos"])
    # „větrný mlýn“ znamená něco jiného než obě slova zvlášť. Tvary takových spojení slovník nemá.
    if kind == "n" and re.fullmatch(r"[^\W\d_]{2,}( [^\W\d_]{1,}){1,2}", word):
        kind = "s"
    elif not kind or not re.fullmatch(r"[^\W\d_]{2,}", word):
        continue
    # „Řek“ je podstatné jméno, ale s malým písmenem ho nikdo nemyslí.
    if kind == "n" and word[0].isupper():
        kind = "j"
    meanings, points = [], []
    for sense in entry["senses"]:
        tags = set(sense.get("tags", []))
        for gloss in sense.get("glosses", [])[-1:]:
            to = OF.match(gloss)
            if to:
                points.append(("small " if "diminutive" in gloss else "") + "=" + to[1])
            elif "form-of" in tags or tags & SKIP or kind == "j" and NAMES.search(gloss):
                continue
            elif short(gloss):
                meanings.append(short(gloss))
    if not meanings and not points:
        continue
    forms = {word}
    for form in entry.get("forms", []) if kind != "s" else []:
        if not set(form.get("tags", [])) & (SKIP | {"romanization"}):
            forms.update(f for f in re.split(r"[\s,/]+", form["form"]) if re.fullmatch(r"[^\W\d_]{2,}", f))
    if kind == "v":
        # Pomocná slovesa ze složených časů slovem nejsou.
        forms -= {"budu", "budeš", "bude", "budeme", "budete", "budou", "jsem", "jsi", "je", "jsme", "jste", "jsou", "bych", "bys", "by", "bychom", "byste", "se", "si", "byl", "buď", "ať"} - {word}
    old = words.setdefault((word, kind), (set(), []))
    old[0].update(forms)
    old[1].extend(m for m in meanings + points if m not in old[1])


def real(word, kind, depth=0):
    """„sýkorka“ odkazuje na „sýkora“: vezme si její významy."""
    out = []
    for meaning in words.get((word, kind), (0, []))[1]:
        small, eq, to = meaning.partition("=")
        if not eq:
            out.append(meaning)
        elif depth < 3:
            out += [small + m for m in real(to, kind, depth + 1)[:3]]
    return list(dict.fromkeys(out))


# Co Wikislovník nemá nebo říká jen latinsky.
OWN = {("strakapoud", "n"): "spotted woodpecker", ("hejkal", "n"): "wild hairy forest spirit from Czech folklore"}

lines = []
for (word, kind), (forms, _) in words.items():
    meanings = [OWN[word, kind]] if (word, kind) in OWN else real(word, kind)[:6]
    if meanings:
        rest = sorted(forms - {word})
        lines.append(f"{kind}\t{' '.join([word] + rest).lower()}\t{'; '.join(meanings)}")
text = "\n".join(sorted(lines)) + "\n"
with open(sys.argv[2], "wb") as out:
    out.write(gzip.compress(text.encode(), 9, mtime=0))
print(len(lines), "slov,", len(text.encode()) // 1000, "kB,", len(gzip.compress(text.encode(), 9)) // 1000, "kB zabaleno")
