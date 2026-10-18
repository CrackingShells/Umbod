. "$(cd "$(dirname "$0")" && pwd)/lib.sh" || exit 1
mkdir -p bin; ln -sf $U bin/umbod; export PATH=$A/bin:$PATH
mk h; cd $A/h; printf '#!/usr/bin/env bash\n# umbod-managed\nset -e\nexec umbod validate\n' > .git/hooks/pre-commit; chmod +x .git/hooks/pre-commit
printf -- '---\ntopic: alpha\nstate: banana\n---\nb\n' > __threads__/alpha/STATUS.md; git commit -q --no-verify -am bad
$U repair alpha --confirm | sed -n 2p
echo hi > unrelated.txt; git add unrelated.txt; git commit -qm "unrelated" >/dev/null 2>&1; echo "commit after 'repaired' rc=$?"
