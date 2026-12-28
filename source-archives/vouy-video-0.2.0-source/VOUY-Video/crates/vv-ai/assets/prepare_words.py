"""Makes words.bz2 (how to say English words) and letters.bz2 (rules for other words) from CMUdict.

    python3 prepare_words.py cmudict.dict

cmudict.dict comes from https://github.com/cmusphinx/cmudict. Phones are written as one character each, in the order of
PHONES, starting at '#'. Words are sorted and leave out what they share with the word before; the first character says how much.
Rules say which phones a letter stands for between its neighbours. A longer rule wins over a shorter one.
"""
import bz2
import collections
import math
import pathlib
import re
import sys

PHONES = ("AA0 AA1 AA2 AE0 AE1 AE2 AH0 AH1 AH2 AO0 AO1 AO2 AW0 AW1 AW2 AY0 AY1 AY2 B CH D DH EH0 EH1 EH2 ER0 ER1 ER2 EY0 EY1 EY2 F G HH "
          "IH0 IH1 IH2 IY0 IY1 IY2 JH K L M N NG OW0 OW1 OW2 OY0 OY1 OY2 P R S SH T TH UH0 UH1 UH2 UW0 UW1 UW2 V W Y Z ZH").split()
CODE = {p: chr(35 + i) for i, p in enumerate(PHONES)}
# Letters before and after the one that is spoken, from short to long.
SHAPES = [(0, 0), (0, 1), (1, 1), (1, 2), (2, 2), (2, 3), (3, 3), (3, 4), (4, 4)]


def read(path):
    words = {}
    for line in open(path, encoding="utf-8"):
        parts = line.split("#")[0].split()
        if parts and re.fullmatch(r"[a-z']+", parts[0]):
            words[parts[0]] = parts[1:]
    return words


def bare(phone):
    return phone.rstrip("012")


def rates(counts):
    total = collections.Counter()
    for (letter, _), n in counts.items():
        total[letter] += n
    return {k: math.log(n / total[k[0]]) for k, n in counts.items()}


def align(words, rounds=5):
    """Gives every letter no, one or two phones. Repeats until letters and phones agree."""
    counts = collections.Counter()
    for w, phones in words:
        for i, letter in enumerate(w):
            k = i * len(phones) / len(w)
            for j in range(max(0, int(k) - 1), min(len(phones), int(k) + 2)):
                counts[letter, (bare(phones[j]),)] += 1
            counts[letter, ()] += 0.3
    odds, out = rates(counts), []
    for _ in range(rounds):
        counts, out = collections.Counter(), []
        for w, phones in words:
            b, n, m = tuple(map(bare, phones)), len(w), len(phones)
            best = [[-1e9] * (m + 1) for _ in range(n + 1)]
            took = [[0] * (m + 1) for _ in range(n + 1)]
            best[0][0] = 0
            for i in range(n):
                for j in range(m + 1):
                    if best[i][j] <= -1e9:
                        continue
                    for k in range(min(2, m - j) + 1):
                        s = best[i][j] + odds.get((w[i], b[j:j + k]), -12 if k < 2 else -14)
                        if s > best[i + 1][j + k]:
                            best[i + 1][j + k], took[i + 1][j + k] = s, k
            if best[n][m] <= -1e9:
                continue
            j, parts = m, []
            for i in range(n, 0, -1):
                k = took[i][j]
                parts.append(tuple(phones[j - k:j]))
                counts[w[i - 1], b[j - k:j]] += 1
                j -= k
            if best[n][m] / n > -3.5:
                out.append((w, parts[::-1]))
        odds = rates(counts)
    return out


def rules(aligned, least=2):
    tables = [collections.defaultdict(collections.Counter) for _ in SHAPES]
    for w, parts in aligned:
        padded = "#" * 5 + w + "#" * 5
        for i, p in enumerate(parts):
            for table, (a, b) in zip(tables, SHAPES):
                table[padded[i + 5 - a:i + 6 + b]][p] += 1
    kept = [{} for _ in SHAPES]
    for k, (a, b) in enumerate(SHAPES):
        for context, seen in tables[k].items():
            best, n = seen.most_common(1)[0]
            guess = None
            for j in range(k - 1, -1, -1):
                a2, b2 = SHAPES[j]
                short = context[a - a2:a + 1 + b2]
                if short in kept[j]:
                    guess = kept[j][short]
                    break
            if guess != best and n - seen.get(guess, 0) >= least:
                kept[k][context] = best
    return kept


def main():
    here = pathlib.Path(__file__).parent
    words = read(sys.argv[1])
    lines, before = [], ""
    for w in sorted(words):
        same = 0
        while same < min(len(w), len(before), 25) and w[same] == before[same]:
            same += 1
        lines.append(chr(65 + same) + w[same:] + " " + "".join(CODE[p] for p in words[w]))
        before = w
    (here / "words.bz2").write_bytes(bz2.compress("\n".join(lines).encode()))
    kept = rules(align([(w, p) for w, p in words.items() if "'" not in w and len(w) > 1]))
    lines = [c + " " + "".join(CODE[p] for p in v) for table in kept for c, v in sorted(table.items())]
    (here / "letters.bz2").write_bytes(bz2.compress("\n".join(lines).encode()))
    print(len(words), "words", len(lines), "rules")


main()
