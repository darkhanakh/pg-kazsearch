#!/usr/bin/env bash
# Start a release image the way the README does and check what it promises.
#   docker/test-image.sh IMAGE stemmer
#   docker/test-image.sh IMAGE search [STEMMER_IMAGE]
# With STEMMER_IMAGE, also open a database that the plain image created.
set -euo pipefail

image=$1 kind=$2 stemmer_image=${3:-}
name=kazsearch-image-test
cd "$(dirname "$0")/.."

cleanup() {
    docker rm -fv "$name" >/dev/null 2>&1 || true
    docker volume rm "$name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

start() {
    docker rm -fv "$name" >/dev/null 2>&1 || true
    docker run -d --name "$name" -e POSTGRES_PASSWORD=test "$@" >/dev/null
    # The entrypoint first runs a temporary server that does not listen on TCP.
    for _ in $(seq 60); do
        docker exec "$name" pg_isready -q -h 127.0.0.1 && return
        sleep 1
    done
    docker logs "$name"
    return 1
}
sql() { docker exec -i "$name" psql -U postgres -v ON_ERROR_STOP=1 -qAt "$@"; }
check() {
    [ "$2" = "$3" ] || { echo "$image: $1: got '$2', want '$3'" >&2; exit 1; }
    echo "$image: $1"
}
search() {
    sql <<'SQL'
SET client_min_messages = warning;
CREATE TABLE articles (id int, title text, body text);
INSERT INTO articles VALUES (1, 'Қазақстан өзендері', 'Ертіс, Жайық және Сырдария.'), (2, 'Өнім сапасы', NULL);
DO $$ BEGIN PERFORM kazakh_search_index('articles', body => 'body', title => 'title'); END $$;
SELECT id FROM kazakh_search(NULL::articles, 'казакстандагы озендер');
SQL
}

if [ "$kind" = stemmer ]; then
    start "$image"
    sql -c "CREATE EXTENSION pg_kazsearch"
    check "stems" "$(sql -c "SELECT ts_lexize('pg_kazsearch_dict', 'мектептеріміздегі')")" "{мектеп}"
    exit
fi

start "$image"
check "search works after one command" "$(search)" 1
sql -c "CREATE DATABASE suite"
sql -d suite < docker/init-search.sql
sql -d suite < pg_ext/tests/kazakh_search.sql | grep -q 'all tests passed'
echo "$image: kazakh_search tests pass"

start "$image" postgres -c work_mem=8MB
check "search works with the user's own flags" "$(search)" 1

if [ -n "$stemmer_image" ]; then
    # PostgreSQL 18 images keep the data one directory higher.
    data=$(docker image inspect "$image" --format '{{range $path, $_ := .Config.Volumes}}{{$path}}{{end}}')
    docker volume create "$name" >/dev/null
    start -v "$name:$data" "$stemmer_image"
    sql -c "CREATE EXTENSION pg_kazsearch"
    start -v "$name:$data" "$image"
    sql -c "CREATE EXTENSION pg_textsearch"
    check "search works on a database from the plain image" "$(search)" 1
fi
