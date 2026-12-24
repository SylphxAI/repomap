set -euo pipefail
curl -fsSL --retry 3 https://github.com/SylphxAI/repomap/releases/download/v2.0.0/repomap-linux-x64-gnu.tar.gz -o r.tgz
echo '72da208c9de4fafe65abef081c54450e3ef12141017106f7fa0bbcb3d0213bd6  r.tgz' | sha256sum -c -
tar -xzf r.tgz repomap
mv repomap v2
./v2 version
XDG_CACHE_HOME="$PWD/cache" ./v2 model
mv cache/sylphx/models .
echo 'df93307cdf4d3ade475a604e0370a5136004f31909cd66755b7277ea2be6597f  models/potion-code-16M-v2/model.q8
 d362448ae36811959eb3f87051040e9a66c499c83229ea25baddc2b9ac8d0364  models/potion-code-16M-v2/vocab.txt' | sed 's/^ //' | sha256sum -c -
chmod -R a+rX models
docker build -t trial trial
python3 trial/smoke.py v2 scip rg aider
python3 -m venv .venv
.venv/bin/pip install -q tiktoken==0.12.0 cryptography
.venv/bin/python trial/run.py --smoke dev
