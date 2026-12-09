# usage: check-colors <png> [minimum unique colours, default 32]
# fails for a blank, single colour or nearly flat screenshot
file="${1:?usage: check-colors <png> [minimum]}"
minimum="${2:-32}"
colors="$(magick identify -format %k "$file")"
echo "$file: $colors unique colours (minimum $minimum)"
if [ "$colors" -lt "$minimum" ]; then
    echo "error: $file looks blank, only $colors unique colours" >&2
    exit 1
fi
