import contextlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import check_pr


class Disclosure(unittest.TestCase):
    def test_takes_any_wording(self):
        for text in (
            "## AI disclosure\n\nNo AI used.",
            "## AI Disclosure\r\n\r\n- Implementation: Some Model via Some Tool\r\n- Human verification: played it\r\n",
            "### ai-disclosure\nWritten by me, a chatbot explained the error.",
            "Fix.\n\nAI disclosure: none",
            "**AI disclosure:** autocomplete only",
            "**AI Disclosure**\n\nnenhuma IA",
            "- AI disclosure: tests only",
            "## AI disclosure\n### Code\nby hand\n## Next\nmore",
            "## AI disclosure\n<!-- help -->\nNone.",
        ):
            with self.subTest(text):
                self.assertTrue(check_pr.disclosure(text))

    def test_refuses_what_says_nothing(self):
        for text in (
            None,
            "",
            "Fixes the map.",
            "No AI disclosure was asked of me, so here is none",
            "## AI disclosure",
            "## AI disclosure\n\n<!-- No AI used. -->\n",
            "## AI disclosure\n<!-- not closed\nNo AI used.",
            "## AI disclosure\n\n-\n\n## How to verify\nRun it.",
            "<!--\n## AI disclosure\nNo AI used.\n-->",
        ):
            with self.subTest(text):
                self.assertFalse(check_pr.disclosure(text))

    def test_the_template_has_the_part_and_leaves_it_open(self):
        text = (ROOT / ".github/pull_request_template.md").read_text(encoding="utf-8")
        self.assertEqual(check_pr.disclosure(text), "")
        self.assertTrue(check_pr.disclosure(text + "\nNo AI used.\n"))

    def test_every_example_of_the_guide_passes(self):
        guide = (ROOT / "CONTRIBUTING.md").read_text(encoding="utf-8")
        examples = [part.split("```", 1)[0] for part in guide.split("```markdown\n")[1:]]
        self.assertGreaterEqual(len(examples), 2)
        for text in examples:
            with self.subTest(text):
                self.assertTrue(check_pr.disclosure(text))

    def test_reads_a_file_and_an_event(self):
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            body, event = Path(folder, "body.md"), Path(folder, "event.json")
            for text, code in (("## AI disclosure\nNone.", 0), ("Nothing.", 1), (None, 1)):
                event.write_text(json.dumps({"pull_request": {"body": text}}), encoding="utf-8")
                self.assertEqual(check_pr.main(["--event", str(event)]), code)
                body.write_text("\ufeff" + (text or ""), encoding="utf-8")
                self.assertEqual(check_pr.main([str(body)]), code)


if __name__ == "__main__":
    unittest.main()
