# The repository's gates, one target each, so a human, an agent and CI run the
# same command. No target rewrites a file: a gate that edits the tree is not a
# gate.
.PHONY: test check docs package hooks release-dry

CARGO_MANIFEST := skills/umbod/scripts/umbod/Cargo.toml
CRATE_DIR := skills/umbod/scripts/umbod

test:
	cargo test --locked --manifest-path $(CARGO_MANIFEST)

check:
	python3 tools/check_plugin.py --root . --spec plugin.spec.json
	@if command -v claude >/dev/null 2>&1; then \
		claude plugin validate .claude-plugin/plugin.json; \
	else \
		echo "claude not on PATH: plugin manifest validation skipped"; \
	fi

docs:
	cargo build --release --manifest-path $(CARGO_MANIFEST)
	cd $(CRATE_DIR) && cargo run --quiet --example regen_docs -- --check

# Packages the crate and builds it from its own tarball, so a file missing from
# `include` fails here and not on the release. It runs on a committed tree.
package:
	cargo package --locked --manifest-path $(CARGO_MANIFEST)

hooks:
	@if command -v cog >/dev/null 2>&1; then \
		cog install-hook commit-msg; \
		echo "commit-msg hook installed into $$(git rev-parse --git-path hooks)"; \
	else \
		echo "cog not on PATH: install cocogitto, or rely on CI's commit check"; \
	fi

release-dry:
	python3 tools/release.py --dry-run
