# Layer-merge transforms applied between parse and draw (see keymap-drawer-src/TRANSFORM.md).
# Each --move-layer takes SRC or SRC:FIELD and TARGET or TARGET:FIELD; a field move
# copies one legend (default tap) into the target layer's corner and drops the source layer.
TRANSFORM_ARGS = --move-layer symbols base:tr \
  --move-layer k_base konomu:tl \
  --move-layer k_sec konomu:tr \
  --move-layer k_num konomu:bl \
  --move-layer k_sym konomu:br

render:
	keymap -c keymap-drawer/config.yaml parse -z ./config/corne.keymap > keymap-drawer/corne.yml
	keymap -c keymap-drawer/config.yaml transform keymap-drawer/corne.yml $(TRANSFORM_ARGS) > keymap-drawer/corne-merged.yml
	keymap -c keymap-drawer/config.yaml draw keymap-drawer/corne-merged.yml > keymap-drawer/corne.svg
	trunk build -C ./keymap-drawer/

watch:
	watchexec -w ./config/ -w keymap-drawer/config.yaml 'make render'


get-firmware:
	mkdir -p firmware/
	rm firmware/corne_right-nice_nano_v2-zmk.uf2 firmware/corne_left-nice_nano_v2-zmk.uf2
	gh run download $(shell gh run list --workflow 'Build ZMK firmware' -b main -L 1 -s completed  --json 'databaseId' --jq '.[].databaseId')
