import test from 'node:test';
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {mkdtempSync,mkdirSync,writeFileSync,unlinkSync,rmdirSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,dirname} from 'node:path';

// Exercise the CLI's actual package traversal chain after the security overrides.
const require=createRequire(import.meta.url);
const cliRequire=createRequire(require.resolve('@angular/cli/package.json'));
const pacoteRequire=createRequire(cliRequire.resolve('pacote/package.json'));
const packlist=pacoteRequire('npm-packlist');
const glob=pacoteRequire('glob');

test('Angular CLI package traversal keeps npm ignore and glob behavior on a fictional package',async()=>{
  const dir=mkdtempSync(join(tmpdir(),'vs-build-fixture-'));
  const files={
    'package.json':JSON.stringify({name:'fixture',version:'1.0.0'}),
    '.npmignore':'*.log\n!important.log\nnested/private*\n',
    '.npmrc':'synthetic setting',
    'keep.js':'keep', 'discard.log':'discard', 'important.log':'keep',
    'nested/visible.js':'keep', 'nested/private.js':'discard',
  };
  try {
    mkdirSync(join(dir,'nested'));
    for(const [name,content] of Object.entries(files)) writeFileSync(join(dir,name),content);
    const tree={path:dir,package:{name:'fixture',version:'1.0.0'},isProjectRoot:true,edgesOut:new Map()};
    const result=await packlist(tree);
    assert.deepEqual(result.sort(),['important.log','keep.js','nested/visible.js','package.json'].sort());
    assert.deepEqual((await glob.glob('nested/*.js',{cwd:dir})).map(path=>path.replaceAll('\\','/')).sort(),['nested/private.js','nested/visible.js']);
  } finally {
    for(const name of Object.keys(files)) unlinkSync(join(dir,name));
    rmdirSync(join(dir,'nested'));rmdirSync(dir);
  }
});
