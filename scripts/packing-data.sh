#!/usr/bin/env bash
# Fetches the literature's instances the cutting-plan bench runs on (docs/model/packing.md#bench)
# into target/packing-data, laid out as PackingSolver's data/ folder:
#
#   scripts/packing-data.sh
#
#   onedimensional/   bars: Falkenauer, Scholl, Schwerin, Wäscher, Gschwind (PackingSolver's
#                     archive, its SHA-256 checked) and Gschwind's best known values
#   rectangle/        sheets: Berkey and Wang, Martello and Vigo, with the best known values
#                     of guillotine bin packing, turned (UR, 3NHR) or not (UO, 3NHO), in
#                     unlimited stages (U) or three (3N), and of free placement, turned or
#                     not (no guillotine: « Rectangle »); Cintra et al.'s, several formats
#                     at a cost in two stages, with the best known costs (2NHO, 2NHR);
#                     and with many copies per kind, in three homogeneous stages (3HAO,
#                     3HVO: Cintra et al., Alvarez-Valdés et al., Imahori et al., others)
#
# Both come from PackingSolver (github.com/fontanf/packingsolver), pinned to one commit and one
# archive. The instances are not in Skraft's repository: they are the literature's, gathered by
# PackingSolver. Run it again to fetch them anew; it needs curl, git and xz.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/target/packing-data"
commit=51ea17c173b9fe9e4ba810ede538c7cc885d05f2
archive=https://github.com/fontanf/packingsolver/releases/download/data-onedimensional-v1/onedimensional.tar.xz
archive_sha=6cbec0d1408fabfb2636dddf82be658423320e6aa167c0f8f66cc914a093d267

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

echo "PackingSolver's data at $commit"
git -C "$work" init -q repo
git -C "$work/repo" remote add origin https://github.com/fontanf/packingsolver.git
git -C "$work/repo" sparse-checkout set --no-cone \
  /data/rectangle/berkey1987/ /data/rectangle/martello1998/ \
  /data/rectangle/data_bin_packing_uo.csv /data/rectangle/data_bin_packing_ur.csv \
  /data/rectangle/data_bin_packing_3nho.csv /data/rectangle/data_bin_packing_3nhr.csv \
  /data/rectangle/data_bin_packing_oriented.csv /data/rectangle/data_bin_packing_rotation.csv \
  /data/rectangle/cintra2008/ \
  /data/rectangle/data_variable_sized_bin_packing_2nho_cintra2008.csv \
  /data/rectangle/data_variable_sized_bin_packing_2nhr_cintra2008.csv \
  /data/rectangle/cintra2008_1bintype/ /data/rectangle/alvarez2002/ \
  /data/rectangle/imahori2005/ /data/rectangle/cung2000/ /data/rectangle/fayard1998/ \
  /data/rectangle/hifi1997a/ /data/rectangle/oliveira1990/ /data/rectangle/tschoke1995/ \
  /data/rectangle/wang1983/ \
  /data/rectangle/data_bin_packing_3hao_cintra2008.csv \
  /data/rectangle/data_bin_packing_3hao_imahori2005.csv \
  /data/rectangle/data_bin_packing_3hvo_alvarez2002.csv \
  /data/rectangle/data_bin_packing_3hvo_others.csv \
  /data/onedimensional/data_gschwind2016.csv
git -C "$work/repo" fetch -q --depth 1 --filter=blob:none origin "$commit"
git -C "$work/repo" checkout -q FETCH_HEAD

echo "the one-dimensional archive"
curl -sSfL -o "$work/onedimensional.tar.xz" "$archive"
echo "$archive_sha  $work/onedimensional.tar.xz" | shasum -a 256 -c --quiet
tar -xJf "$work/onedimensional.tar.xz" -C "$work"

# Its own folders only: ocl/ holds the cut lists scripts/packing-ocl.sh harvested.
rm -rf "$out/rectangle" "$out/onedimensional"
mkdir -p "$out"
mv "$work/repo/data/rectangle" "$out/rectangle"
mv "$work/onedimensional" "$out/onedimensional"
cp "$work/repo/data/onedimensional/data_gschwind2016.csv" "$out/onedimensional/"
echo "$out: $(find "$out" -name '*_items.csv' | wc -l | tr -d ' ') instances"
