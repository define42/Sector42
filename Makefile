.DEFAULT_GOAL := build
.PHONY: setup build serve test weapons

HOST ?= 127.0.0.1
PORT ?= 3000
TARGET := wasm32-unknown-unknown
# build.sh reads the release module from the workspace target directory.
export CARGO_TARGET_DIR := $(CURDIR)/target
TOOLS := $(CARGO_TARGET_DIR)/wasm-tools
export PATH := $(TOOLS)/bin:$(PATH)
BINDGEN_VERSION := $(shell awk -F '"' '/^name = "wasm-bindgen"$$/ { getline; print $$2; exit }' Cargo.lock)

setup:
	@rustup target list --installed | grep -qx $(TARGET) || rustup target add $(TARGET)
	@test -n "$(BINDGEN_VERSION)" || { echo "Missing wasm-bindgen in Cargo.lock" >&2; exit 1; }
	@if [ "$$(wasm-bindgen --version 2>/dev/null)" != "wasm-bindgen $(BINDGEN_VERSION)" ]; then \
		cargo install --locked --root "$(TOOLS)" --version "=$(BINDGEN_VERSION)" wasm-bindgen-cli --bin wasm-bindgen; \
	fi

build: setup
	./build.sh
	python3 -B tools/arenas.py

serve: build
	python3 -m http.server "$(PORT)" --bind "$(HOST)" --directory web

test: setup
	cargo test --locked --workspace
	cargo check --locked --target $(TARGET) -p sector42-client
	python3 -B -m unittest discover -s tests -p 'test_*.py'

weapons:
	python3 tools/bundle_weapons.py
