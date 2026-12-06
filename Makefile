# Layer-merge transforms applied between parse and draw (see keymap-drawer-src/TRANSFORM.md).
# Each --move-layer takes SRC or SRC:FIELD and TARGET or TARGET:FIELD; a field move
# copies one legend (default tap) into the target layer's corner and drops the source layer.
TRANSFORM_ARGS = --move-layer symbols base:tr
  #--move-layer k_base konomu:tl \
  #--move-layer k_sec konomu:tr \
  #--move-layer k_num konomu:bl \
  #--move-layer k_sym konomu:br

render:
	keymap -c keymap-drawer/config.yaml parse -z ./config/corne.keymap > keymap-drawer/corne.yml
	keymap -c keymap-drawer/config.yaml transform keymap-drawer/corne.yml $(TRANSFORM_ARGS) > keymap-drawer/corne-merged.yml
	keymap -c keymap-drawer/config.yaml draw keymap-drawer/corne-merged.yml > keymap-drawer/corne.svg
	trunk build -C ./keymap-drawer/

watch:
	watchexec -w ./config/ -w keymap-drawer/config.yaml 'make render'

# Unit tests (pure logic, no browser) plus wasm-bindgen-test browser tests
# (needs chromium + chromedriver on PATH).
test:
	cargo test --manifest-path keymap-drawer/Cargo.toml
	cd keymap-drawer && wasm-pack test --headless --chrome

# Coverage of the host tests only. wasm32-unknown-unknown has no
# profiler_builtins, so -C instrument-coverage can't run there and the
# browser tests cannot contribute coverage data; to move the number, move
# logic into pure functions covered by `make test`.
coverage:
	cargo llvm-cov --manifest-path keymap-drawer/Cargo.toml --html --output-dir keymap-drawer/target/llvm-cov-html
	@echo "html report: $(CURDIR)/keymap-drawer/target/llvm-cov-html/html/index.html"


get-firmware:
	mkdir -p firmware/
	rm firmware/corne_right-nice_nano_v2-zmk.uf2 firmware/corne_left-nice_nano_v2-zmk.uf2
	gh run download $(shell gh run list --workflow 'Build ZMK firmware' -b main -L 1 -s completed  --json 'databaseId' --jq '.[].databaseId')
