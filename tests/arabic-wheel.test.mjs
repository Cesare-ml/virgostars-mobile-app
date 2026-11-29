import test from 'node:test';
import assert from 'node:assert/strict';
import {chartLots} from '../src/app/astro/chart-lots.ts';
import {applyArabicWheel} from '../src/app/astro/arabic-wheel.ts';

function chart(sun,ascendant) {
  const house={ascendant,mc:0,ds:(ascendant+180)%360,ic:180,house:Array.from({length:12},(_,i)=>(ascendant+i*30)%360)};
  return {planets:Object.fromEntries(Object.entries({Sun:sun,Moon:60,Mercury:30,Venus:40,Mars:50,Jupiter:70,Saturn:80}).map(([name,longitude])=>[name,{longitude}])),houses:{placido:house}};
}
test('all shared Studio formulas are accepted by the renderer adapter for day and night, with or without new moon',()=>{
  let count=0;
  for(const input of [chart(0,90),chart(120,90),chart(310,350)]) for(const moon of [undefined,285]) {
    const lots=chartLots(input,'placido',true,moon);
    for(const part of [...lots.parts.essentials,...lots.parts.houses.flat()]) {
      const output={planets:{...input.planets},partiArabe:{}},options={mostraPartiArabe:false,partiArabe:{}};
      assert.equal(applyArabicWheel(output,options,input.houses.placido,{part,kleroi:lots.kleroi}),true,`${lots.sect}: ${part.name} ${part.formula}`);
      assert.equal(options.partiArabe.formulaSelezionataIndex,0);
      assert.equal(output.partiArabe.essenziali[0].longitude,part.longitude);
      count++;
    }
  }
  assert.ok(count>400);
});
test('missing references or a longitude that differs from the formula cannot activate projection',()=>{
  const data=chart(0,90),lots=chartLots(data,'placido',true),original=lots.parts.essentials[0];
  const options={mostraPartiArabe:false,partiArabe:{}},output={planets:{...data.planets},partiArabe:{}};
  const part={...original,rendererFormula:{...original.rendererFormula,longitude:(original.longitude+10)%360}};
  assert.equal(applyArabicWheel(output,options,data.houses.placido,{part,kleroi:lots.kleroi}),false);
  assert.equal(options.mostraPartiArabe,false);
  assert.equal(Object.hasOwn(output.planets,'Daimon'),false);
  const misleading={...original,longitude:(original.longitude+20)%360};
  assert.equal(applyArabicWheel(output,options,data.houses.placido,{part:misleading,kleroi:lots.kleroi}),false);
});
test('legacy MC and uppercase DAIMON references use renderer-supported axis and kleros names',()=>{
  for(const [data,name,expected] of [[chart(0,90),'morte dei fratelli','ASSE-mc'],[chart(120,90),'compravendita','Daimon']]) {
    const lots=chartLots(data,'placido',true);
    const part=lots.parts.houses.flat().find(item=>item.name===name);
    const output={planets:{...data.planets},partiArabe:{}},options={mostraPartiArabe:false,partiArabe:{}};
    assert.equal(applyArabicWheel(output,options,data.houses.placido,{part,kleroi:lots.kleroi}),true);
    assert.equal(output.partiArabe.essenziali[0].nomePianetaHighlight,expected);
    assert.notEqual(part.rendererFormula.nomePianetaHighlight,expected);
  }
});
