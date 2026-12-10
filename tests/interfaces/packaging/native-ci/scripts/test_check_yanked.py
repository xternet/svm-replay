import json
import unittest

from check_yanked import index_path, locked, pinned, problems


LOCK = """version = 4

[[package]]
name = "serde"
version = "1.0.1"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "svm-replay-engine"
version = "0.0.1"
"""

MANIFEST = """[dependencies]
svm-replay-engine = { path = "src/engine", version = "=0.0.1" }
serde = { version = "=1.0.2", features = ["derive"] }
libc = "=0.2.1"
clap = "4"
"""


def index(**crates):
    return lambda name: "\n".join(json.dumps({"vers": version, "yanked": yanked})
                                  for version, yanked in crates[name].items())


class CheckYankedTest(unittest.TestCase):
    def test_reads_registry_lock_entries_and_exact_registry_pins(self):
        self.assertEqual(locked(LOCK), {("serde", "1.0.1")})
        self.assertEqual(pinned(MANIFEST), {("serde", "1.0.2"), ("libc", "0.2.1")})

    def test_reports_yanked_and_unknown_versions_only(self):
        read = index(serde={"1.0.1": True, "1.0.2": False}, libc={"0.2.0": False})
        self.assertEqual(problems({("serde", "1.0.1"), ("serde", "1.0.2"), ("libc", "0.2.1")}, read),
                         ["libc 0.2.1: not on crates.io", "serde 1.0.1: yanked"])

    def test_uses_the_sparse_index_layout(self):
        self.assertEqual([index_path(name) for name in ("cc", "syn", "Serde")],
                         ["2/cc", "3/s/syn", "se/rd/serde"])


if __name__ == "__main__":
    unittest.main()
