.PHONY: build release test gui cli clean

build:
	cd doom && cargo build

release:
	cd doom && cargo build --release

test:
	cd doom && cargo test

gui:
	cd doom && cargo run --bin doom-gui

cli:
	cd doom && cargo run --bin doom

clean:
	rm -rf doom/target
