// Checks every translation against the English reference: no unknown keys,
// same {placeholders}, same markup tags, valid plural forms for the
// language. Reports missing keys (they fall back to English) as a count.
//
//   node scripts/check-i18n.ts            # all languages
//   node scripts/check-i18n.ts fr de      # some

import { readFileSync, readdirSync } from 'node:fs';
import en from '../src/lib/i18n/en.ts';

type Msg = string | Record<string, string>;
const dir = new URL('../src/lib/i18n/', import.meta.url);
const wanted = process.argv.slice(2);
const langs = readdirSync(dir)
	.filter((f) => /^[a-z]{2}\.ts$/.test(f) && f !== 'en.ts')
	.map((f) => f.slice(0, 2))
	.filter((l) => !wanted.length || wanted.includes(l));

const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
const tags = (s: string) =>
	[...s.matchAll(/<\/?(\w+)[^>]*>/g)].map((m) => m[0].replace(/\s.*>/, '>')).sort();
const forms = (m: Msg) => (typeof m === 'string' ? [m] : Object.values(m));
const same = (a: string[], b: string[]) => a.join('|') === b.join('|');

let errors = 0;
for (const lang of langs) {
	const dict = (await import(new URL(`${lang}.ts`, dir).href)).default as Record<string, Msg>;
	const rules = new Set(new Intl.PluralRules(lang).resolvedOptions().pluralCategories);
	const problems: string[] = [];
	for (const [key, msg] of Object.entries(dict)) {
		const ref = (en as Record<string, Msg>)[key];
		if (ref === undefined) {
			problems.push(`${key}: unknown key`);
			continue;
		}
		if (typeof ref === 'string' && typeof msg !== 'string') {
			problems.push(`${key}: plural forms for a plain message`);
			continue;
		}
		if (typeof msg !== 'string') {
			for (const cat of Object.keys(msg))
				if (!rules.has(cat as Intl.LDMLPluralRule))
					problems.push(`${key}: plural form "${cat}" does not exist in ${lang}`);
			if (!('other' in msg)) problems.push(`${key}: missing plural form "other"`);
		}
		const refHolders = [...new Set(forms(ref).flatMap(placeholders))].sort();
		for (const f of forms(msg)) {
			const got = [...new Set(placeholders(f))].sort();
			// A plural form may omit {n} ("one" often reads "a file").
			const need = refHolders.filter((p) => p !== 'n');
			if (!need.every((p) => got.includes(p)) || !got.every((p) => refHolders.includes(p)))
				problems.push(`${key}: placeholders {${got}} instead of {${refHolders}}`);
			if (!same(tags(f), tags(forms(ref)[0])))
				problems.push(`${key}: markup ${tags(f)} instead of ${tags(forms(ref)[0])}`);
		}
	}
	const missing = Object.keys(en).filter((k) => !(k in dict)).length;
	console.log(
		`${lang}: ${Object.keys(dict).length} messages, ${missing} missing, ${problems.length} problems`
	);
	for (const p of problems) console.log(`  ${p}`);
	errors += problems.length;
}

// Messages no page uses: whole keys, or the start of keys built in the code
// (`role.${x}`, label('plan.op', x)).
const src = new URL('../src/', import.meta.url);
const code = readdirSync(src, { recursive: true, encoding: 'utf8' })
	.filter((f) => /\.(svelte|ts)$/.test(f) && !f.includes('i18n/'))
	.map((f) => readFileSync(new URL(f, src), 'utf8'))
	.join('\n');
const whole = new Set([...code.matchAll(/['"`]([\w-]+(?:\.[\w-]+)+)['"`]/g)].map((m) => m[1]));
const starts = [
	...[...code.matchAll(/`([\w-]+(?:\.[\w-]+)*[._])\$\{/g)].map((m) => m[1]),
	...[...code.matchAll(/\blabel\('([\w.-]+)',/g)].map((m) => `${m[1]}.`)
];
const unused = Object.keys(en).filter((k) => !whole.has(k) && !starts.some((p) => k.startsWith(p)));
if (unused.length) console.log(`unused: ${unused.join(' ')}`);

process.exit(errors || unused.length ? 1 : 0);
