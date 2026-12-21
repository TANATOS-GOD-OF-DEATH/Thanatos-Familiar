#!/usr/bin/env bash
set -euo pipefail
source "$(dirname -- "$0")/package.sh"
case "$#" in
    0) ;;
    1) [[ $1 == --purge ]] || die 'Использование: ./uninstall.sh [--purge]'
       printf 'Удалить также настройки, реплики и журналы Олега? Введите УДАЛИТЬ: '
       read -r answer && [[ $answer == УДАЛИТЬ ]] || die 'Удаление отменено.' ;;
    *) die 'Использование: ./uninstall.sh [--purge]' ;;
esac
for i in "${!files[@]}"; do
    f=${files[$i]}
    if owned "$i"; then
        rm -- "$f"
    elif [[ -e $f || -L $f ]]; then
        printf 'Пропускаю изменённый или посторонний файл %s\n' "$f" >&2
    fi
done
if own_startup; then rm -- "$startup"; fi
if (( ${#hashes[@]} == 4 )); then rm -- "$manifest"; fi
if [[ ! -L $oleg && ! -L $data/$id/characters ]]; then
    for i in "${!words[@]}"; do
        if original_words "$i" || [[ ${1:-} == --purge ]]; then rm -f -- "$oleg/${words[$i]}"; fi
    done
    rmdir -- "$oleg" "$data/$id/characters" 2>/dev/null || :
fi
if (( ${#previous[@]} == 4 )); then rm -f -- "$word_manifest"; fi
rmdir -- "$data/$id" 2>/dev/null || :
if [[ ${1:-} == --purge ]]; then
    for d in "$config/$id" "$state/$id"; do
        [[ ! -L $d ]] || die "Не удаляю данные через ссылку $d"
    done
    rm -f -- "$config/$id/settings.conf" "$config/$id/disks.conf" "$state/$id/events.log" "$state/$id/events.log.1"
    rmdir -- "$config/$id" "$state/$id" 2>/dev/null || :
fi
printf 'Удаление завершено.\n'
