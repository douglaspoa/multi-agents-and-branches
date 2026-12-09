// O lado Rust do app como UM texto: o lib.rs + os módulos que saíram dele em 09/12 (corte do monolito).
// Os testes que conferem "o Rust faz X" pelo código-fonte leem daqui, sem depender de em qual arquivo o trecho mora.
import { readFileSync } from 'node:fs';
// os módulos que saíram do lib.rs são os que ele reexporta inteiros: `mod x;` seguido de `use x::*;`
const MODULOS = [...readFileSync(new URL('../src-tauri/src/lib.rs', import.meta.url), 'utf8').matchAll(/^mod ([a-z_]+);\nuse \1::\*;$/gm)].map((x) => x[1]);
const ler = (f) => readFileSync(new URL('../src-tauri/src/' + f, import.meta.url), 'utf8');
let cache = null;
// Ao sair do lib.rs, cada item de topo ganhou `pub(crate)` (o resto do app precisa enxergar). Os testes foram escritos
// contra o texto de antes ("#[tauri::command]\nfn nome("), então aqui o prefixo novo sai — o que se confere é o corpo.
const semPrefixo = (t) => t.replace(/^pub\(crate\) (?=(?:async )?fn |static |const |struct |enum |type |trait )/gm, '');
export function rustDoApp() { return cache || (cache = [ler('lib.rs')].concat(MODULOS.map((m) => semPrefixo(ler(m + '.rs')))).join('\n')); }
