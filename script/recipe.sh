#!/bin/sh
# Writes the recipe reflex.sh runs, from the packs named, as one file: what
# a release publishes and an ISP signs.
#
#   script/recipe.sh packs/linux packs/broadcom-wl > reflex.recipe
#
# The line that reads the agent's own memory is left out: in a script it
# would read whatever tool opened the file.
set -eu
[ $# -gt 0 ] || { echo "usage: $0 PACK_DIR..." >&2; exit 2; }
name='' limit=65536
for p in "$@"; do
    r=$p/pack.recipe
    name=${name:+$name+}$(sed -n 's/^name //p' "$r")
    l=$(sed -n 's/^limit //p' "$r")
    [ "${l:-0}" -gt "$limit" ] && limit=$l
done
echo "cpecontainers-recipe 1"
echo "name $name"
echo "limit $limit"
for p in "$@"; do
    grep -vE '^(cpecontainers-recipe|name|limit) |^(#|$)|/proc/self/' "$p/pack.recipe"
done
