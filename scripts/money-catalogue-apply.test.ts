import { afterEach, describe, expect, test } from 'bun:test'
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'

const root = join(import.meta.dir, '..')
const product = 'repomap'
const defaultBranch = 'main'
const catalogue = readFileSync(join(root, 'config/money-catalogue.json'), 'utf8')
const dirs: string[] = []
afterEach(() => {
	for (const dir of dirs.splice(0)) rmSync(dir, { recursive: true, force: true })
})

const FAKE_CURL = `#!/usr/bin/env bash
out=""; fmt=""; method="GET"; url=""; data=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    -w) fmt="$2"; shift 2 ;;
    -X) method="$2"; shift 2 ;;
    -H|-d) shift 2 ;;
    --data) data="$2"; shift 2 ;;
    -sS|--fail-with-body) shift ;;
    *) url="$1"; shift ;;
  esac
done
echo "$method $url" >> "$FAKE_LOG"
answer() {
  if [ -n "$out" ]; then printf '%s' "$1" > "$out"; else printf '%s' "$1"; fi
  if [ -n "$fmt" ]; then printf '%s' "$2"; fi
}
case "$url" in
  *audience=sylphx-access*) answer '{"value":"jwt-fixture"}' 200 ;;
  */v1/access/github/token) answer "$FAKE_EXCHANGE_BODY" "$FAKE_EXCHANGE_CODE" ;;
  */price_catalogs/default*)
    printf '%s' "$data" > "$RUNNER_TEMP/patch.json"
    answer '{}' "$FAKE_MONEY_CODE" ;;
  *) answer '{"unexpected":true}' 404 ;;
esac
`
const GRANTED = JSON.stringify({
	['api_' + 'key']: 'fixture-api-key',
	key: { name: 'orgs/o/projects/p/envs/e/api_keys/k' },
	active_after_ms: 0,
})

function run(env: Record<string, string> = {}, input = catalogue) {
	const dir = mkdtempSync(join(tmpdir(), 'money-catalogue-apply-'))
	dirs.push(dir)
	const curl = join(dir, 'curl')
	writeFileSync(curl, FAKE_CURL)
	chmodSync(curl, 0o755)
	const log = join(dir, 'calls.log')
	writeFileSync(log, '')
	mkdirSync(join(dir, 'config'))
	writeFileSync(join(dir, 'config/money-catalogue.json'), input)
	const bunDir = process.execPath.replace(/\/[^/]+$/, '')
	const result = Bun.spawnSync(['bash', join(root, 'scripts/money-catalogue-apply.sh')], {
		cwd: dir,
		env: {
			PATH: [dir, bunDir, '/usr/bin', '/bin', '/usr/local/bin'].join(delimiter),
			ACCESS_NAME: `${product}-money-catalogue-preview`,
			ACTIONS_ID_TOKEN_REQUEST_URL: 'https://token.invalid/request?x=1',
			ACTIONS_ID_TOKEN_REQUEST_TOKEN: 'fixture',
			RUNNER_TEMP: dir,
			FAKE_LOG: log,
			FAKE_EXCHANGE_BODY: GRANTED,
			FAKE_EXCHANGE_CODE: '200',
			FAKE_MONEY_CODE: '200',
			...env,
		},
	})
	return {
		status: result.exitCode,
		calls: readFileSync(log, 'utf8').split('\n').filter(Boolean),
		patch: join(dir, 'patch.json'),
	}
}

describe('money catalogue apply script', () => {
	const exchange = [
		'GET https://token.invalid/request?x=1&audience=sylphx-access',
		'POST https://api.sylphx.com/v1/access/github/token',
	]
	const apply = [
		...exchange,
		'PATCH https://api.sylphx.com/v1/orgs/o/projects/p/envs/e/price_catalogs/default?allow_missing=true',
	]

	test('only patches the checked-in recovery catalogue', () => {
		const result = run()
		expect(result.status).toBe(0)
		expect(result.calls).toEqual(apply)
		expect(JSON.parse(readFileSync(result.patch, 'utf8'))).toEqual(JSON.parse(catalogue))
	})

	test('refuses invalid or nonempty catalogues before requesting credentials', () => {
		for (const input of ['', '{', '{}', catalogue + catalogue,
			'{"spec":{"features":[],"products":[{}]}}', '{"spec":{"features":[{}],"products":[]}}']) {
			const result = run({}, input)
			expect(result.status).not.toBe(0)
			expect(result.calls).toEqual([])
		}
	})

	test('stops on exchange or PATCH failure', () => {
		const refused = run({ FAKE_EXCHANGE_CODE: '403' })
		expect(refused.status).not.toBe(0)
		expect(refused.calls).toEqual(exchange)
		const failed = run({ FAKE_MONEY_CODE: '500' })
		expect(failed.status).not.toBe(0)
		expect(failed.calls).toEqual(apply)
	})
})

describe('money catalogue workflow', () => {
	const workflow = Bun.YAML.parse(readFileSync(join(root, '.github/workflows/money-catalogue.yml'), 'utf8')) as {
		on: { push: { branches: string[]; paths: string[] }; pull_request: { paths: string[] } }
		jobs: Record<
			string,
			{
				needs?: string
				if?: string
				env?: Record<string, string>
				permissions?: Record<string, string>
				steps: { run?: string }[]
			}
		>
	}

	test('offline tests run on PRs; writes run only after tests on the default branch', () => {
		expect(workflow.on.push.branches).toEqual([defaultBranch])
		expect(workflow.on.push.paths).toEqual(['config/money-catalogue.json'])
		for (const path of [
			'config/money-catalogue.json',
			'scripts/money-catalogue-apply.sh',
		]) {
			expect(workflow.on.pull_request.paths).toContain(path)
		}
		expect(workflow.jobs.test.permissions?.['id-token']).toBeUndefined()
		expect(workflow.jobs.test.steps.map((step) => step.run).filter(Boolean)).toEqual([
			'bun test scripts/money-catalogue-apply.test.ts',
			'python3 scripts/money-access-verify.test.py',
		])
		expect(workflow.jobs.preview.needs).toBe('test')
		expect(workflow.jobs.production.needs).toBe('preview')
		for (const job of [workflow.jobs.preview, workflow.jobs.production]) {
			expect(job.if).toBe(`github.event_name != 'pull_request' && inputs.verify_only != true && github.ref == 'refs/heads/${defaultBranch}'`)
			expect(job.steps.map((step) => step.run).filter(Boolean)).toEqual([
				'bash scripts/money-catalogue-apply.sh',
			])
		}
	})

	test('apply jobs receive only their Access declaration', () => {
		for (const stage of ['preview', 'production']) {
			expect(workflow.jobs[stage].env).toEqual({ ACCESS_NAME: `${product}-money-catalogue-${stage}` })
		}
	})
})
