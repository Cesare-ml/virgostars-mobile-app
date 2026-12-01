import type {AccountFormDraft,AccountFormDraftResult,AccountFormDraftState} from '../native/account-form-draft-contract';

export type FormDraftQueueStatus='idle'|'saving'|'saved'|'blocked'|'closed';
type Transport=Readonly<{
  read:()=>Promise<AccountFormDraftResult>;
  commit:(expected:number,draft:AccountFormDraft|null,binding:string)=>Promise<AccountFormDraftResult>;
}>;
function fingerprint(draft:AccountFormDraft|null):string {
  if(!draft) return 'null';
  const p=draft.place;
  return JSON.stringify([draft.sourceChartId,draft.name,draft.utc,draft.timeZone,draft.occurrence,draft.latitude,draft.longitude,draft.placeQuery,
    p ? [p.id,p.name,p.latitude,p.longitude,p.country,p.countryName,p.region,p.zone,p.population] : null]);
}

/** Serializes edits. An uncertain reply is acknowledged only by reading back
 * the exact revision and form; it never rebases over a competing draft. */
export class AccountFormDraftQueue {
  private revision:number;
  private pending:AccountFormDraft|undefined;
  private active:Promise<boolean>|undefined;
  private stopped=false;
  private blocked=false;
  private uncertain:{expected:number;draft:AccountFormDraft}|undefined;
  private readonly transport:Transport;
  private readonly changed:(status:FormDraftQueueStatus)=>void;
  private readonly binding:string;
  private acknowledged:string;
  constructor(initial:AccountFormDraftState,transport:Transport,changed:(status:FormDraftQueueStatus)=>void) {
    this.revision=initial.revision;this.binding=initial.binding;this.acknowledged=fingerprint(initial.draft);this.transport=transport;this.changed=changed;
  }
  enqueue(draft:AccountFormDraft):void {
    if(this.stopped) return;
    if(this.blocked) {this.pending=draft;return;}
    if(!this.active && fingerprint(draft)===this.acknowledged) {this.changed('saved');return;}
    this.pending=draft;this.changed('saving');
    if(!this.active) this.active=this.drain();
  }
  async flush():Promise<boolean> {
    if(this.stopped || this.blocked) return false;
    return this.active ? this.active : true;
  }
  close():void {this.stopped=true;this.pending=undefined;this.uncertain=undefined;this.changed('closed');}
  retry():Promise<boolean> {
    if(this.stopped || !this.blocked || !this.uncertain || this.active) return Promise.resolve(false);
    const {expected,draft}=this.uncertain;
    this.changed('saving');
    this.active=this.retryUncertain(expected,draft);
    return this.active;
  }
  private async retryUncertain(expected:number,draft:AccountFormDraft):Promise<boolean> {
    try {
      let observed=await this.transport.read();
      if(this.stopped) return false;
      if(observed.kind==='ready' && observed.state.binding===this.binding && observed.state.revision===expected) {
        observed=await this.transport.commit(expected,draft,this.binding);
        if(this.stopped) return false;
        if(observed.kind==='unconfirmed') observed=await this.transport.read();
      }
      if(this.stopped) return false;
      if(observed.kind!=='ready' || observed.state.binding!==this.binding || observed.state.revision!==expected+1 || fingerprint(observed.state.draft)!==fingerprint(draft)) {
        this.changed('blocked');return false;
      }
      this.revision=observed.state.revision;this.acknowledged=fingerprint(draft);this.uncertain=undefined;this.blocked=false;
      if(this.pending) return await this.drain();
      this.changed('saved');return true;
    } catch {if(!this.stopped) this.changed('blocked');return false;}
    finally {this.active=undefined;}
  }
  private async drain():Promise<boolean> {
    try {
      while(this.pending && !this.stopped) {
        const draft=this.pending;this.pending=undefined;
        const expected=this.revision;
        let result=await this.transport.commit(expected,draft,this.binding);
        if(this.stopped) return false;
        if(result.kind==='unconfirmed') {
          const observed=await this.transport.read();
          if(this.stopped) return false;
          if(observed.kind==='ready' && observed.state.binding===this.binding && observed.state.revision===expected+1 && fingerprint(observed.state.draft)===fingerprint(draft)) result=observed;
        }
        if(result.kind!=='ready' || result.state.binding!==this.binding || result.state.revision!==expected+1 || fingerprint(result.state.draft)!==fingerprint(draft)) {
          this.uncertain={expected,draft};this.blocked=true;this.changed('blocked');return false;
        }
        this.revision=result.state.revision;this.acknowledged=fingerprint(draft);
      }
      if(!this.stopped) this.changed('saved');
      return !this.stopped;
    } catch {this.blocked=true;if(!this.stopped) this.changed('blocked');return false;}
    finally {this.active=undefined;}
  }
}
