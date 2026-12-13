#!/bin/sh
# Один раз на каждом Mac: сертификат, которым подписывается StreamDeck.app (bundle.macOS.signingIdentity в tauri.conf.json).
#
# Зачем. Разрешение «Универсальный доступ» macOS выдаёт подписи программы. Без сертификата подпись ad-hoc:
# программу узнают по хешу файла, а он меняется при каждой сборке - и разрешение приходилось выдавать заново.
# С постоянным сертификатом программу узнают по нему: разрешение переживает пересборки.
# Сертификат самоподписанный, живёт только в связке ключей этого Mac («login»), в репозиторий не попадает.
#
# Скрипт создаёт сертификат (если его ещё нет) и разрешает codesign подписывать им без вопросов -
# для этого macOS спросит пароль от Mac. Убрать: Связка ключей → «StreamDeck Local Signing» → удалить.
set -e
NAME="StreamDeck Local Signing"
KC="$HOME/Library/Keychains/login.keychain-db"

if security find-certificate -c "$NAME" "$KC" >/dev/null 2>&1; then
  echo "Сертификат «${NAME}» уже есть"
else
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  cat > "$tmp/cert.cnf" <<EOF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $NAME
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
EOF
  # /usr/bin/openssl (LibreSSL): его .p12 понимает security, у OpenSSL 3 - нет
  /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -config "$tmp/cert.cnf" \
    -keyout "$tmp/key.pem" -out "$tmp/cert.pem" 2>/dev/null
  pass=$(head -c 12 /dev/urandom | base64)
  /usr/bin/openssl pkcs12 -export -inkey "$tmp/key.pem" -in "$tmp/cert.pem" -name "$NAME" \
    -passout "pass:$pass" -out "$tmp/cert.p12"
  security import "$tmp/cert.p12" -k "$KC" -P "$pass" -T /usr/bin/codesign >/dev/null
  echo "Сертификат «${NAME}» создан"
fi

echo "Пароль от Mac (тот, которым входишь в систему) — чтобы codesign подписывал этим сертификатом без вопросов:"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -l "$NAME" "$KC" >/dev/null
echo "Готово. Собери программу (npm run build) и выдай «Универсальный доступ» последний раз."
