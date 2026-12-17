SYS_PATH := /usr/bin:/bin:$(PATH)
EVAL_MODEL ?= claude-sonnet-5-5
EVAL_RUNS ?= 3
EVAL_MAX_USD ?= 3

.PHONY: sandbox-ok check fmt lint msrv test cov mutate build dist validate evals demo modtest
DIST := target/plugin-dist
MSRV := $(shell sed -n 's/^rust-version = "\(.*\)"/\1/p' Cargo.toml)
check: fmt lint msrv test cov validate modtest
# CI builds on the crate's rust-version too: catch newer syntax (let chains) before a tag.
msrv: ; cargo +$(MSRV) build -q --locked --all-targets
fmt: ; cargo fmt --check
lint: ; cargo clippy --all-targets -- -D warnings
test: ; cargo test -q
cov: ; cargo llvm-cov --quiet --fail-under-lines 90 --ignore-filename-regex 'main\.rs'
mutate: ; cargo mutants --no-shuffle -j 4
build: ; cargo build --release -q
validate: ; claude plugin validate .
modtest: ; claude plugin test
dist: build ; rm -rf $(DIST) && mkdir -p $(DIST) && cp -R .claude-plugin hooks skills evals $(DIST)/ && rm -rf $(DIST)/evals/results $(DIST)/hooks/tests && mkdir -p $(DIST)/skills/girth/bin && cp target/release/girth $(DIST)/skills/girth/bin/girth
# The eval sandbox (bubblewrap) needs user namespaces; Ubuntu 24.04+ AppArmor blocks them unless bwrap has a profile.
sandbox-ok: ; @bwrap --ro-bind / / --unshare-net true 2>/dev/null || { echo "evals: bubblewrap can't create a sandbox here, so every Bash call would fail. On Ubuntu, run: sudo sh scripts/fix-eval-sandbox.sh"; exit 1; }
evals: sandbox-ok dist ; cd $(DIST) && PATH=$(SYS_PATH) claude plugin eval . --scaffold --trust-plugin --no-publish --ablation none --runs $(EVAL_RUNS) --threshold 0.66 --model $(EVAL_MODEL) --max-cost-usd $(EVAL_MAX_USD) --allow-tools Write Edit Bash
# README demo: real girth commands on public skills (no model calls). Needs asciinema 3 and agg.
demo: build ; asciinema rec --overwrite --headless --window-size 110x30 -c "sh examples/demo/demo.sh" target/demo.cast && agg --font-size 16 --idle-time-limit 2 target/demo.cast assets/demo.gif
