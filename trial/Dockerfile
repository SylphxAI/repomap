FROM node:22-bookworm AS indexers
RUN npm install --prefix /opt/scip --save-exact --ignore-scripts --no-audit --no-fund @sourcegraph/scip-typescript@0.6.2 @sourcegraph/scip-python@0.6.8 typescript@6.0.3 @scip-code/scip@0.10.0 @bufbuild/protobuf@2.17.0
FROM python:3.12-bookworm
RUN apt-get update -qq && apt-get install -y --no-install-recommends ripgrep && rm -rf /var/lib/apt/lists/*
WORKDIR /opt/trial
COPY --from=indexers /usr/local/bin/node /usr/local/bin/node
COPY --from=indexers /opt/scip /opt/scip
ENV PATH=/opt/scip/node_modules/.bin:$PATH TIKTOKEN_CACHE_DIR=/opt/tiktoken PYTHONHASHSEED=0 PYTHONDONTWRITEBYTECODE=1 HOME=/tmp/user PYTHONSAFEPATH=1 XDG_CACHE_HOME=/tmp/user/.cache REPOMAP_EMBED=1 RAYON_NUM_THREADS=4
COPY *deps.txt ./
RUN pip install --no-cache-dir --only-binary=:all: -r aider-deps.txt -r rg-deps.txt && pip install --no-cache-dir --only-binary=:all: --require-hashes -r scip-deps.txt && pip check
COPY aider_map.py lexical.py scip_index.py ./
RUN python -I aider_map.py --prepare && chmod -R a+rX /opt/tiktoken
COPY session.py ./
USER 1000:1000
ENTRYPOINT ["python","-u","/opt/trial/session.py"]
