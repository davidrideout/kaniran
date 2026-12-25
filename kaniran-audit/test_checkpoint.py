"""Tests of checkpoint.py on labelled sentences outside the test set. Needs the files under `corpus/`.

    python -I kaniran-audit/test_checkpoint.py
"""
import gzip
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import checkpoint  # noqa: E402

SENTENCES = {sentence["id"]: sentence for sentence in checkpoint.labelled_sentences()}

HAT = "彼女は彼の帽子を取ろうとした。"
HAT_START = [["彼女", ["かのじょ"], [1483150], True], ["は", ["は"], [2028920], True],
             ["彼", ["かれ"], [1483070], True], ["の", ["の"], [1469800], True]]
HAT_ONE_WORD = HAT_START + [["帽子を取ろうとした", ["ぼうしをとろうとした"], [], True]]
HAT_PARTS = HAT_START + [["帽子", ["ぼうし"], [1519170], True], ["を", ["を"], [2029010], True],
                         ["取ろうとした", ["とろうとした"], [], True]]

WENT = "彼は観光でハワイに行った。"
WENT_START = [["彼", ["かれ"], [1483070], True], ["は", ["は"], [2028920], True], ["観光", ["かんこう"], [1214840], True],
              ["で", ["で"], [2028980], True], ["ハワイ", ["はわい"], [1096400], True], ["に", ["に"], [2028990], True]]
WENT_OKONATTA = WENT_START + [["行った", ["おこなった", "いった"], [10088400, 10352926], True]]
WENT_ITTA = WENT_START + [["行った", ["いった", "おこなった"], [10352926, 10088400], True]]


def group_sentence(group, text, right):
    """A labelled sentence that has one wrong word unless its words are `right`."""
    return {"id": f"{group}/1", "group": group, "text": text,
            "wrong": lambda words: set() if words == right else {(5, 14, "帽子を取ろうとした", "cut")}}


class VersionsTest(unittest.TestCase):
    def test_a_version_is_its_last_commit_that_changed_kaniran_core(self):
        # the tag 0.5.0 is on d1ba927, which changed the Dockerfile
        self.assertEqual(checkpoint.commit_of("0.5.0"), "b6cdd734")
        self.assertEqual(checkpoint.commit_of("4818bb3"), "4818bb36")
        self.assertEqual(checkpoint.commit_of("ichiran"), "ichiran")
        self.assertEqual(checkpoint.tags_by_commit()["b6cdd734"], "0.5.0")

    def test_make_refuses_changes_that_are_not_committed(self):
        with mock.patch.object(checkpoint, "git", return_value=" M kaniran-core/src/dict/path.rs"), \
                mock.patch.object(checkpoint, "build") as build:
            with self.assertRaisesRegex(SystemExit, "not committed"):
                checkpoint.make(checkpoint.REPO, False)
            build.assert_not_called()


class ScoringTest(unittest.TestCase):
    def test_wrong_words_of_a_judged_sentence(self):
        cases = [
            ("gold_tatoeba/S0275", HAT, HAT_ONE_WORD, {(5, 14, "帽子を取ろうとした", "cut")}),
            ("gold_tatoeba/S0275", HAT, HAT_PARTS, set()),
            ("gold_tatoeba/S0073", WENT, WENT_OKONATTA, {(9, 12, "行った", "reading")}),
            ("gold_tatoeba/S0073", WENT, WENT_ITTA, set()),
            ("gold_tatoeba/S0073", WENT, [["東京", ["とうきょう"], [], True]], set()),  # not a word of the text
        ]
        for sentence_id, text, words, expected in cases:
            sentence = SENTENCES[sentence_id]
            self.assertEqual((sentence["text"], sentence["group"]), (text, "tatoeba_dev"))
            self.assertEqual(sentence["wrong"](words), expected, (sentence_id, words))

    def test_wrong_words_of_a_hand_annotated_sentence(self):
        sentence = SENTENCES["gsd/dev-s457"]
        self.assertEqual((sentence["text"], sentence["group"]), ("享年84。", "hand_annotated"))
        life = ["享年", ["きょうねん"], [1233300], True]
        cases = [
            ([life, ["84", ["はちじゅうよん"], [], True]], set()),
            ([life], {(2, 4, "84", "missing")}),
            ([], {(0, 2, "享年", "missing"), (2, 4, "84", "missing")}),  # no word at all
            ([["東京", ["とうきょう"], [], True]], set()),  # not a word of the text
        ]
        for words, expected in cases:
            self.assertEqual(sentence["wrong"](words), expected, words)

    def test_a_divided_set_has_a_dev_and_a_test_group(self):
        groups = {sentence["group"] for sentence in SENTENCES.values()}
        self.assertEqual(groups, set(checkpoint.GROUPS))


class TableTest(unittest.TestCase):
    def test_rows_count_the_sentences_every_version_has(self):
        kept = [
            {"commit": "4818bb36", "made_on": "2026-12-24", "differ": {"252k": 80000, "1_5m": 400000}},
            {"commit": "b6cdd734", "made_on": "2026-12-23", "differ": {"252k": 59743, "1_5m": 357539}},
            {"commit": "ichiran", "made_on": "2026-12-24", "differ": {}},
        ]
        words = {
            "ichiran": {HAT: HAT_ONE_WORD, WENT: WENT_OKONATTA},
            "b6cdd734": {HAT: HAT_ONE_WORD},
            "4818bb36": {HAT: HAT_PARTS, WENT: WENT_ITTA},
        }
        sentences = [group_sentence("tatoeba_dev", HAT, HAT_PARTS), group_sentence("hand_annotated", WENT, WENT_ITTA)]
        rows = checkpoint.table_rows(kept, {"b6cdd734": "0.5.0"}, sentences, words.get)
        self.assertEqual(rows, [
            ["ichiran", "ichiran", "2026-12-24", 0, 0, 1, 0, 1, 0, 0, 0, 0],
            ["0.5.0", "b6cdd734", "2026-12-23", 59743, 357539, 1, 0, 1, 0, 0, 0, 0],
            ["-", "4818bb36", "2026-12-24", 80000, 400000, 1, 0, 0, 0, 0, 0, 0],
        ])
        self.assertEqual({len(row) for row in rows}, {len(checkpoint.COLUMNS)})


class CompareTest(unittest.TestCase):
    def test_labelled_changes_counts_every_group_and_lists_no_test_sentence(self):
        for old, new, change, more in ((HAT_ONE_WORD, HAT_PARTS, "fixed", -1), (HAT_PARTS, HAT_ONE_WORD, "broken", 1)):
            sentences = [group_sentence("tatoeba_dev", HAT, HAT_PARTS), group_sentence("tatoeba_test", HAT, HAT_PARTS)]
            counts, rows = checkpoint.labelled_changes(sentences, {HAT: old}, {HAT: new})
            for group in ("tatoeba_dev", "tatoeba_test"):
                self.assertEqual({name: count for name, count in counts[group].items() if count},
                                 {change: 1, "more": more}, (group, change))
            self.assertEqual([(row["id"], row["change"], row["word"]) for row in rows],
                             [("tatoeba_dev/1", change, "帽子を取ろうとした")])
            self.assertEqual(rows[0]["new"], checkpoint.written(new))

    def test_a_word_wrong_in_both_is_neither_fixed_nor_broken(self):
        cut_in_two = WENT_START + [["行っ", ["いっ"], [], True], ["た", ["た"], [], True]]
        cases = [
            (WENT_START, WENT_OKONATTA, 0),  # no word, then a wrong reading
            (WENT_OKONATTA, cut_in_two, 1),  # a wrong reading, then two wrong cuts
        ]
        for old, new, more in cases:
            counts, rows = checkpoint.labelled_changes([SENTENCES["gold_tatoeba/S0073"]], {WENT: old}, {WENT: new})
            self.assertEqual((counts["tatoeba_dev"], rows), ({"fixed": 0, "broken": 0, "more": more}, []), new[-1])

    def test_labelled_changes_leaves_out_equal_and_missing_sentences(self):
        sentences = [group_sentence("tatoeba_dev", HAT, HAT_PARTS), group_sentence("tatoeba_dev", WENT, WENT_ITTA)]
        counts, rows = checkpoint.labelled_changes(sentences, {HAT: HAT_ONE_WORD}, {HAT: HAT_ONE_WORD, WENT: WENT_ITTA})
        self.assertEqual((dict(counts), rows), ({}, []))

    def test_corpus_changes_says_which_side_is_ichiran_s(self):
        cases = [
            (HAT_ONE_WORD, HAT_PARTS, HAT_ONE_WORD, "old is ichiran's"),
            (HAT_PARTS, HAT_ONE_WORD, HAT_ONE_WORD, "new is ichiran's"),
            (HAT_PARTS, HAT_START, HAT_ONE_WORD, "neither is ichiran's"),
        ]
        for old, new, ichiran, expected in cases:
            counts, rows = checkpoint.corpus_changes({HAT: old}, {HAT: new}, {HAT: ichiran}, set())
            self.assertEqual(dict(counts), {"changed": 1, expected: 1})
            self.assertEqual(rows, [{"text": HAT, "ichiran": expected, "old": checkpoint.written(old),
                                     "new": checkpoint.written(new)}])

    def test_corpus_changes_lists_no_test_sentence(self):
        counts, rows = checkpoint.corpus_changes({HAT: HAT_ONE_WORD}, {HAT: HAT_PARTS}, {HAT: HAT_ONE_WORD}, {HAT})
        self.assertEqual((counts["changed"], rows), (1, []))

    def test_corpus_changes_leaves_out_a_change_of_entry_only(self):
        text = "小説の題の事だったのでございますもの。"
        noun, particle = [["もの", ["もの"], [1502390], True]], [["もの", ["もの"], [2780660], True]]
        counts, rows = checkpoint.corpus_changes({text: noun}, {text: particle}, {text: noun}, set())
        self.assertEqual((dict(counts), rows), ({}, []))

    def test_written_shows_every_reading(self):
        self.assertEqual(checkpoint.written(WENT_OKONATTA[-2:]), "に(に) 行った(おこなった/いった)")


class FilesTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.ledger = "sentence\tbugs\toutput\n00002df0a1ffcf65\tB21\t45164a0a0162bc8f\n0001334caca92e42\tB16\td2754f3cbcf700d1\n"
        (self.folder / "cli_full.ledger.tsv").write_text(self.ledger, encoding="utf-8")
        fixtures = mock.patch.dict(checkpoint.FIXTURES, {"252k": self.folder / "cli_full.parquet"})
        fixtures.start()
        self.addCleanup(fixtures.stop)

    def test_a_passing_ledger_is_kept(self):
        self.assertEqual(checkpoint.check_ledger("true", "252k", self.folder), 2)
        with gzip.open(self.folder / "ledger_252k.tsv.gz", "rt", encoding="utf-8") as kept:
            self.assertEqual(kept.read(), self.ledger)
        self.assertFalse((self.folder / "gate_252k.log").exists())

    def test_a_failing_ledger_stops_and_leaves_the_log(self):
        with self.assertRaisesRegex(SystemExit, "do not have their approved output"):
            checkpoint.check_ledger("false", "252k", self.folder)
        self.assertTrue((self.folder / "gate_252k.log").exists())
        self.assertFalse((self.folder / "ledger_252k.tsv.gz").exists())

    def test_read_words(self):
        with mock.patch.object(checkpoint, "CHECKPOINTS", self.folder):
            (self.folder / "b6cdd734").mkdir()
            with gzip.open(self.folder / "b6cdd734" / "words_252k.jsonl.gz", "wt", encoding="utf-8") as out:
                out.write(json.dumps({"text": HAT, "words": HAT_PARTS}, ensure_ascii=False) + "\n")
            self.assertEqual(checkpoint.read_words("b6cdd734", "252k"), {HAT: HAT_PARTS})
            with self.assertRaisesRegex(SystemExit, "is not kept"):
                checkpoint.read_words("88093d3f", "252k")


if __name__ == "__main__":
    unittest.main()
