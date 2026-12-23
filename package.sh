# Shared by install.sh and uninstall.sh, never installed.
die() { printf '%s\n' "$*" >&2; exit 1; }
(( EUID != 0 )) || die 'Запустите от обычного пользователя без sudo.'
[[ $HOME == /* && $HOME != *[[:cntrl:]]* ]] || die 'Недопустимый HOME.'
id=thanatos-familiar
data=${XDG_DATA_HOME:-}
config=${XDG_CONFIG_HOME:-}
state=${XDG_STATE_HOME:-}
[[ $data == /* ]] || data=$HOME/.local/share
[[ $config == /* ]] || config=$HOME/.config
[[ $state == /* ]] || state=$HOME/.local/state
# Do not follow a redirected application directory, especially during --purge.
[[ ! -L $data/$id ]] || die "Проверьте ссылку $data/$id"
binary=$HOME/.local/bin/$id
desktop=$data/applications/$id.desktop
icon=$data/icons/hicolor/32x32/apps/$id.png
license=$data/$id/DejaVu-LICENSE
manifest=$data/$id/installation.sha256
startup=$config/autostart/$id.desktop
# Keep the four legacy positions so a v0.1.2 ownership manifest can be migrated.
files=("$binary" "$desktop" "$icon" "$license")
icon_sizes=(32 16 24 48 64 128 256)
icon_indices=(2)
for size in "${icon_sizes[@]:1}"; do
    icon_indices+=("${#files[@]}")
    files+=("$data/icons/hicolor/${size}x${size}/apps/$id.png")
done
manifest_valid() {
    (( ${#hashes[@]} == 4 || ${#hashes[@]} == ${#files[@]} ))
}
owner=X-Thanatos-Familiar=true
digest() { local sum; sum=$(sha256sum < "$1"); printf '%s' "${sum%% *}"; }
hashes=()
if [[ -f $manifest && ! -L $manifest ]]; then
    mapfile -t hashes < "$manifest"
fi
owned() {
    local path=${files[$1]} expected=${hashes[$1]:-}
    [[ -f $path && ! -L $path && $expected =~ ^[[:xdigit:]]{64}$ && $(digest "$path") == "$expected" ]]
}
own_startup() {
    [[ -f $startup && ! -L $startup ]] && grep -Fxq "$owner" "$startup"
}
oleg=$data/$id/characters/oleg
words=(polite.txt sarcastic.txt bold.txt uncensored.txt)
word_manifest=$data/$id/phrases.sha256
previous=()
if [[ -f $word_manifest && ! -L $word_manifest ]]; then mapfile -t previous < "$word_manifest"; fi
original_words() {
    local file=$oleg/${words[$1]} sum=${previous[$1]:-}
    [[ -f $file && ! -L $file && $sum =~ ^[[:xdigit:]]{64}$ && $(digest "$file") == "$sum" ]]
}
