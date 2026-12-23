#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
source ./package.sh
[[ $# == 0 ]] || die 'Использование: ./install.sh'
[[ ! -L $manifest ]] && { [[ ! -e $manifest ]] || manifest_valid; } || die "Проверьте $manifest"
for i in "${!files[@]}"; do
    f=${files[$i]}
    if [[ -e $f || -L $f ]]; then
        owned "$i" || die "Не заменяю посторонний или изменённый файл $f"
    fi
done
if [[ -e $startup || -L $startup ]]; then
    own_startup || die "Чужая запись автозапуска: $startup"
fi
if [[ -f Cargo.toml ]]; then
    if [[ -d .rustup/toolchains ]]; then export RUSTUP_HOME=$PWD/.rustup; fi
    if [[ -d .cargo/registry ]]; then export CARGO_HOME=$PWD/.cargo; fi
    cargo build --release --locked --offline --target-dir target
    src=target/release/$id
else
    src=./$id
    [[ -f $src && ! -L $src && -x $src ]] || die 'Release binary missing.'
fi
deps=$(LC_ALL=C ldd "$src") || die 'Не удалось проверить библиотеки.'
if [[ $deps == *'not found'* ]]; then die "$deps"; fi

# Stage each file on its destination filesystem, including during a live upgrade.
tmp=()
cleanup() { if (( ${#tmp[@]} )); then rm -f -- "${tmp[@]}"; fi; }
trap cleanup EXIT
stage() {
    mkdir -p -- "${1%/*}"
    tmp+=("$(mktemp -- "$1.XXXXXXXX")")
    [[ -f ${tmp[-1]} ]] || die 'Не удалось создать временный файл.'
}
for f in "${files[@]}" "$manifest"; do stage "$f"; done
install -m 755 "$src" "${tmp[0]}"
# Escape the quoted Exec argument, then escape the desktop string.
escaped=$(printf '%s' "$binary" | sed 's/["$`\\]/\\&/g;s/%/%%/g;s/\\/\\\\/g')
exec_line="Exec=\"$escaped\""
cat > "${tmp[1]}" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Thanatos Familiar
Comment=Олег — стажёр смерти
Comment[ru]=Олег — стажёр смерти
$exec_line
Icon=$id
Terminal=false
Categories=Utility;
$owner
DESKTOP
chmod 644 "${tmp[1]}"
for j in "${!icon_sizes[@]}"; do
    size=${icon_sizes[$j]}
    i=${icon_indices[$j]}
    install -m 644 "assets/hicolor/${size}x${size}/apps/$id.png" "${tmp[$i]}"
done
install -m 644 assets/DejaVu-LICENSE "${tmp[3]}"
manifest_index=${#files[@]}
for i in "${!files[@]}"; do printf '%s\n' "$(digest "${tmp[$i]}")"; done > "${tmp[$manifest_index]}"
startup_index=-1
if own_startup; then
    stage "$startup"
    startup_index=$(("${#tmp[@]}"-1))
    while IFS= read -r line || [[ -n $line ]]; do
        if [[ $line == Exec=* ]]; then line=$exec_line; fi
        printf '%s\n' "$line"
    done < "$startup" > "${tmp[$startup_index]}"
    grep -Fxq "$exec_line" "${tmp[$startup_index]}" || die 'В автозапуске нет Exec.'
fi
# Seed missing phrase files. Existing user resources remain byte-for-byte intact.
[[ ! -L $oleg && ! -L $data/$id/characters && ! -L $word_manifest ]] || die 'Проверьте путь к репликам.'
stage "$word_manifest"
word_index=$(("${#tmp[@]}"-1))
declare -a replacements=()
for i in "${!words[@]}"; do
    dest=$oleg/${words[$i]}
    if [[ ! -e $dest && ! -L $dest ]]; then
        stage "$dest"
        install -m 644 "characters/oleg/${words[$i]}" "${tmp[-1]}"
        replacements[$i]=${tmp[-1]}
        digest "${tmp[-1]}" >> "${tmp[$word_index]}"
    else
        printf 'Сохраняю пользовательский файл %s\n' "$dest"
        printf '%s' "${previous[$i]:-custom}" >> "${tmp[$word_index]}"
    fi
    printf '\n' >> "${tmp[$word_index]}"
done
for i in "${!replacements[@]}"; do mv -fT -- "${replacements[$i]}" "$oleg/${words[$i]}"; done
mv -fT -- "${tmp[$word_index]}" "$word_manifest"
for i in "${!files[@]}"; do mv -fT -- "${tmp[$i]}" "${files[$i]}"; done
mv -fT -- "${tmp[$manifest_index]}" "$manifest"
if (( startup_index >= 0 )); then mv -fT -- "${tmp[$startup_index]}" "$startup"; fi
printf 'Установлено: %s\n' "$binary"
