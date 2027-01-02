.PHONY: build test build-win build-linux build-mac build-mac-x64 build-msix bump bump-minor bump-major

export CMAKE_POLICY_VERSION_MINIMUM = 3.5

OS := $(shell uname -s)

build:
ifeq ($(OS),Linux)
	$(MAKE) build-linux
else ifeq ($(OS),Darwin)
	$(MAKE) build-mac
else
	$(MAKE) build-win
endif

test:
	cd rust-desktop && cargo test -p nrl-core --lib

build-win:
	cd rust-desktop && cargo build --release -p nrl-gpui --target x86_64-pc-windows-msvc

build-linux:
	cd rust-desktop && cargo build --release -p nrl-gpui --target x86_64-unknown-linux-gnu

build-mac:
	cd rust-desktop && rustup target add aarch64-apple-darwin && cargo build --release -p nrl-gpui --target aarch64-apple-darwin

build-mac-x64:
	cd rust-desktop && rustup target add x86_64-apple-darwin && cargo build --release -p nrl-gpui --target x86_64-apple-darwin

build-msix:
	powershell -ExecutionPolicy Bypass -File packaging/store/build-msix.ps1

bump:
	@bash scripts/bump-version.sh patch

bump-minor:
	@bash scripts/bump-version.sh minor

bump-major:
	@bash scripts/bump-version.sh major
