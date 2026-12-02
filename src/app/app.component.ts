import { Component, ElementRef, OnDestroy, OnInit, ViewChild, computed, effect, signal } from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import {accountCreate,accountDelete,accountOperation,accountUpdate,accountReconcile,accountApplySnapshot,accountConflictView,accountAcceptRemote,accountMergeConflict,accountKeepMissing,accountFormDraftRead,accountFormDraftCommit,accountImportSnapshot} from './native/account';
import type {AccountUpdateStatus} from './native/account-update-contract';
import type {InboundConflict} from './native/account-inbound-contract';
import type {AccountImportIssue} from './native/account-import-contract';
import {updateConflictList,isCreateIssueReason,type SyncConflict,type CreateIssue,type CreateIssueReason} from './native/account-reconcile-contract';
import type {ConflictView} from './native/account-conflict-contract';
import {planAccountChartCreate} from './astro/account-chart-create';
import {planConflictMerge,type ConflictChoice} from './astro/account-conflict-merge';
import {AccountFormDraftQueue,type FormDraftQueueStatus} from './astro/account-form-draft-queue';
import type {AccountFormDraft,AccountFormDraftState} from './native/account-form-draft-contract';
import type {AccountChart, AccountFailure, AccountOperation, AccountStatus} from './native/account-contract';
import { countryLabel, placeLabel, type Place } from './astro/place-search';
import {searchPlaceCatalog} from './astro/place-search-client';
import { chartInspectorAxes, chartInspectorRows, formatDegreeInSign as formatPosition, ZODIAC_NAMES } from './astro/chart-inspector';
import { pointLabel } from './astro/point-labels';
import { nextPlanetSelection } from './astro/planet-selection';
import { civilTimeToUtc, instantToCivil, instantToCivilExact, planRelocation, skyStepTarget, type CivilTime, type RelocationMode, type RelocationResult, type SkyStep } from './astro/civil-time';
import { ChartWheelComponent, type ChartMode, type OverlayChart } from './astro/chart-wheel.component';
import { ChartSettingsComponent, aspectLabel, aspectSymbol } from './chart-settings.component';
import { PrivacyPolicyComponent } from './privacy-policy.component';
import {ASPECT_DEFINITIONS, defaultChartSettings, sanitizeChartSettings, type ChartSettings} from './chart-settings';
import {buildTemaRenderData, dodecatemoriaRows, formatDegreeInSign} from './astro/tema-render-data';
import {aspectTable} from './astro/aspect-table';
import {commonHouseSystems,synastryHouseRows} from './astro/synastry-houses';
import {deviceLocale,type UiTheme} from './ui-preferences';
import { calculateChart } from './native/chart-calculation';
import type { ChartCalculationResult, HouseSystemId } from './native/chart-calculation-contract';
import {ephemerisStatus, importEphemeris, usnoSelection, type EphemerisStatus, type ImportResult} from './native/ephemeris-import';
import {archiveOperation} from './native/chart-archive';
import {newChartId, validChartRecord, hideAccountCharts, guardArchiveResponse, type ArchiveOperation, type ArchiveResult, type SavedChartV1, type ChartRecordV1} from './native/chart-archive-contract';
import {filterArchive} from './archive-search';
import {DEFAULT_STARTUP, type StartupPreference} from './startup-preference';
import {readStartup, writeStartup} from './native/startup-preference';
import {readDeviceUi, readDeviceChart, readDeviceStars, writeDeviceUi, writeDeviceChart, writeDeviceStars} from './native/device-preferences';
import {chartElements} from './astro/elements';
import {chartHeaderTime} from './astro/chart-header';
import {pointGlyph,zodiacGlyph} from './astro/glyph-paths';
import {SETTINGS_ENTRIES,filterSettings,type SettingsPage} from './settings-menu';
import {fixedStars} from './native/fixed-stars';
import type {FixedStarsResult} from './native/fixed-stars-contract';
import {fixedStarDisplay,starWithinMagnitude} from './astro/fixed-star-display';
import {fixedStarChartContact,visibleDodecatemoriaLongitudes,visibleNatalLongitudes,type StarChartContact} from './astro/fixed-star-contacts';
import {chartLots,type ArabicPartRow} from './astro/chart-lots';
import {applyArabicWheel,type ArabicWheelSelection} from './astro/arabic-wheel';
import {synodEvents} from './native/synod-events';
import type {SynodRecord,SynodResult} from './native/synod-events-contract';
import {orderSynods,synodInstants} from './astro/synod-selection';
import {filterWheelKleroi,type KleroiFilter} from './astro/kleroi-wheel';
import {previousNewMoon} from './native/previous-new-moon';
import type {PreviousNewMoon} from './native/previous-new-moon-contract';
import {acknowledgeMoment,peekMoment,type MomentCapture} from './native/moment-shortcut';
import {prepareAccountChart} from './astro/account-chart';

type Tab = 'chart' | 'new-chart' | 'archive' | 'settings';
type ChartPanel = 'chart' | 'latitude' | 'planets' | 'aspects' | 'elements' | 'kleroi' | 'dodecatemoria' | 'tools';
type NavigationState = {tab:Tab; panel:ChartPanel; setting:SettingsPage|null; depth:number};
type Locale = 'it' | 'en';
type RuntimeInfo = { platform: string; mode: string; schema_version: number };
type ChartPlace = {zone: string; latitude: string; longitude: string; label: string};
type SessionChart = {id: number; name: string; utcIso: string; place: ChartPlace; result: Extract<ChartCalculationResult, {kind: 'ready'}>; house: HouseSystemId | null};
type NavigationBase = {utcIso: string; place: ChartPlace; result: Extract<ChartCalculationResult, {kind: 'ready'}>};
type PendingSkyStep = {kind: 'ambiguous' | 'nonexistent'; civil: string; baseUtc: string; zone: string};
type FormBackup = {name:string;utc:string;timezone:string;occurrence:''|'earlier'|'later';latitude:string;longitude:string;query:string;place:Place|null};
type AccountChartFailure='missing'|'invalid'|'unknown_zone'|'nonexistent'|'changed'|'calculation';
function archiveRecord(chart:SavedChartV1):ChartRecordV1 {
  const {id,name,utcIso,timeZone,latMicro,lngMicro,placeName}=chart;
  return {id,name,utcIso,timeZone,latMicro,lngMicro,placeName};
}

const messages = {
  it: {
    chartTitle: 'Tema astrologico',
    archiveTitle: 'Il mio archivio',
    settingsTitle: 'Impostazioni',
    language: 'Lingua',
    home: 'Home',
    chart: 'Carta',
    archive: 'Archivio',
    settings: 'Opzioni'
  },
  en: {
    chartTitle: 'Astrological chart',
    archiveTitle: 'My library',
    settingsTitle: 'Settings',
    language: 'Language',
    home: 'Home',
    chart: 'Chart',
    archive: 'Library',
    settings: 'Settings'
  }
} as const;

@Component({
  selector: 'app-root',
  standalone: true,
  imports: [ChartWheelComponent, ChartSettingsComponent, PrivacyPolicyComponent],
  templateUrl: './app.component.html',
  styleUrl: './app.component.css'
})
export class AppComponent implements OnInit, OnDestroy {
  readonly pendingMoment=signal<MomentCapture|null>(null);
  readonly momentAckError=signal(false);
  readonly momentReadError=signal(false);
  private momentReadBusy=false;
  private selectedMomentId:string|null=null;
  private async refreshMoment():Promise<void> {
    if(this.momentReadBusy || this.destroyed || document.hidden || this.runtime()!=='android' || !this.preferencesReady()) return;
    this.momentReadBusy=true;
    try {
      const result=await peekMoment();
      if(this.destroyed) return;
      this.momentReadError.set(result.kind==='unavailable');
      if(result.kind!=='ready' || !result.capture) return;
      const capture=result.capture;
      this.pendingMoment.set(capture);
      if(this.tab()==='chart' && !this.calculating() && !this.overlayBusy() && !this.archiveBusy()) this.openMoment();
    } finally {this.momentReadBusy=false;}
  }
  retryMoment():void {void this.refreshMoment();}
  openMoment():void {
    const capture=this.pendingMoment();
    if(!capture || this.calculating() || this.overlayBusy() || this.archiveBusy() || this.tab()==='new-chart') return;
    this.openNewChart();
    if(this.tab()!=='new-chart') return;
    const local=instantToCivilExact(capture.epochMs,this.timezone);
    if(!local) {this.timeError.set('unknown_zone');return;}
    this.utc=local.civil;this.occurrence=local.occurrence;this.selectedMomentId=capture.id;
  }
  readonly accountState=signal<AccountStatus|'checking'|'not_available'>('checking');
  readonly accountBusy=signal(false);
  readonly accountCanCreate=signal(false);
  readonly accountCanManage=signal(false);
  readonly pendingAccountCreate=signal<string|null>(null);
  readonly accountCreateNotice=signal('');
  readonly accountCreateIssues=signal<readonly CreateIssue[]>([]);
  readonly accountUpdateNotice=signal('');
  readonly accountSyncNotice=signal('');
  readonly accountInboundNotice=signal('');
  readonly accountImportNotice=signal('');
  readonly accountImportIssues=signal<readonly AccountImportIssue[]>([]);
  readonly accountInboundConflicts=signal<readonly InboundConflict[]>([]);
  readonly pendingKeepMissing=signal<string|null>(null);
  readonly accountConflicts=signal<readonly SyncConflict[]>([]);
  readonly accountConflictReview=signal<ConflictView|null>(null);
  readonly pendingAcceptRemote=signal<string|null>(null);
  readonly pendingConflictMerge=signal<string|null>(null);
  readonly conflictNameChoice=signal<ConflictChoice>('local');
  readonly conflictTimeChoice=signal<ConflictChoice>('local');
  readonly conflictPlaceChoice=signal<ConflictChoice>('local');
  readonly pendingAccountDelete=signal<string|null>(null);
  readonly pendingKeepDelete=signal<string|null>(null);
  readonly accountDeleteNotice=signal('');
  readonly accountError=signal<AccountFailure|null>(null);
  readonly accountCharts=signal<readonly AccountChart[]>([]);
  readonly accountSynced=signal(false);
  readonly accountChartError=signal<AccountChartFailure|null>(null);
  readonly pendingAccountAmbiguity=signal<AccountChart|null>(null);
  readonly accountSavedForm=signal<AccountFormDraftState|null>(null);
  readonly accountFormStatus=signal<FormDraftQueueStatus|'loading'|'unavailable'>('idle');
  readonly pendingDiscardForm=signal(false);
  readonly pendingAbandonForm=signal(false);
  private formDraftQueue:AccountFormDraftQueue|null=null;
  private formDraftSource:string|null=null;
  private accountViewSource:string|null=null;
  private accountViewActive=false;
  private accountEpoch=0;
  private accountAutoTimer:ReturnType<typeof setTimeout>|undefined;
  private accountNextDelay=300_000;
  private readonly onAccountOnline=():void=>{
    if(!document.hidden && this.accountState()==='resume_available' && !this.accountBusy()) void this.accountAction('resume');
    else this.wakeAccountSync();
  };
  private wakeAccountSync():void {this.clearAccountSyncTimer();this.scheduleAccountSync(1000);}
  private scheduleAccountSync(delay:number):void {
    if(this.destroyed || this.accountAutoTimer!==undefined || document.hidden || this.accountState()!=='connected') return;
    this.accountAutoTimer=setTimeout(()=>{
      this.accountAutoTimer=undefined;
      if(this.destroyed || document.hidden || this.accountState()!=='connected') return;
      if(this.accountBusy() || this.archiveBusy() || !this.preferencesReady() || this.startupBusy() || this.calculating() || this.overlayBusy() || !navigator.onLine) {this.scheduleAccountSync(30_000);return;}
      void this.accountAction('sync').finally(()=>this.scheduleAccountSync(this.accountNextDelay));
    },delay);
  }
  private clearAccountSyncTimer():void {
    if(this.accountAutoTimer!==undefined) clearTimeout(this.accountAutoTimer);
    this.accountAutoTimer=undefined;
  }
  async accountAction(operation:AccountOperation):Promise<void> {
    if(this.accountBusy() && operation!=='close') return;
    if(operation==='sync' && (this.archiveBusy() || !this.preferencesReady() || this.startupBusy() || this.calculating() || this.overlayBusy())) return;
    // A queued form belongs to the previous native session. Never carry its
    // pending payload into a newly authenticated profile.
    if((operation==='begin' || operation==='resume') && this.formDraftQueue) {this.accountFormStatus.set('blocked');return;}
    if(operation==='close' && this.formDraftQueue) {
      const queue=this.formDraftQueue,barrier=++this.accountEpoch;this.accountBusy.set(true);
      const saved=await queue.flush();
      if(this.destroyed || barrier!==this.accountEpoch) return;
      if(!saved) {this.accountFormStatus.set('blocked');this.accountBusy.set(false);return;}
      queue.close();this.formDraftQueue=null;this.formDraftSource=null;
    }
    const epoch=++this.accountEpoch;this.accountBusy.set(true);this.accountError.set(null);
    if(operation==='begin' || operation==='resume' || operation==='close') {this.accountSavedForm.set(null);this.pendingDiscardForm.set(false);this.pendingKeepDelete.set(null);this.accountCreateIssues.set([]);}
    if(operation==='close' || operation==='sync') {this.accountCharts.set([]);this.accountSynced.set(false);this.pendingAccountAmbiguity.set(null);this.accountChartError.set(null);}
    if(operation==='close') {this.clearOwnedArchiveView();this.clearAccountView();}
    if(operation==='close') {this.clearAccountSyncTimer();this.accountCanCreate.set(false);this.accountCanManage.set(false);this.pendingAccountCreate.set(null);this.pendingAccountDelete.set(null);this.accountConflicts.set([]);this.accountConflictReview.set(null);this.pendingAcceptRemote.set(null);this.pendingConflictMerge.set(null);this.pendingKeepMissing.set(null);this.accountSavedForm.set(null);this.pendingDiscardForm.set(false);this.accountCreateNotice.set('');this.accountDeleteNotice.set('');this.accountUpdateNotice.set('');this.accountSyncNotice.set('');this.accountInboundNotice.set('');this.accountInboundConflicts.set([]);this.accountImportNotice.set('');this.accountImportIssues.set([]);}
    try {
      if(operation==='sync' && this.accountState()==='connected') {
        const reconciliation=await accountReconcile();
        if(this.destroyed || epoch!==this.accountEpoch) return;
        if(reconciliation.kind==='ready') {
          const report=reconciliation.report,it=this.locale()==='it';
          this.accountCreateIssues.update(items=>{
            const remaining=new Map(items.filter(item=>!report.completedIds.includes(item.chartId)).map(item=>[item.chartId,item]));
            if(report.createIssue) remaining.set(report.createIssue.chartId,report.createIssue);
            return [...remaining.values()];
          });
          this.accountNextDelay=report.interrupted ? 60_000 : report.pending ? 45_000 : 300_000;
          const update=report.conflicts.find(item=>item.kind==='update'),deletion=report.conflicts.find(item=>item.kind==='delete');
          this.accountConflicts.set(report.conflicts);
          if((update && !this.accountCanCreate()) || (deletion && !this.accountCanManage())) this.accountSyncNotice.set(it?'Ricollega l’account con i permessi necessari per risolvere i conflitti.':'Reconnect the account with the required permissions to resolve conflicts.');
          else if(report.conflicts.length || report.moreConflicts) this.accountSyncNotice.set(it?'Alcune modifiche richiedono una scelta nell’archivio.':'Some changes need a choice in the library.');
          else if(report.blocked) this.accountSyncNotice.set(it?'Alcune operazioni attendono il permesso dell’account.':'Some operations are waiting for account permission.');
          else if(report.pending || report.interrupted) this.accountSyncNotice.set(it?'Alcune operazioni sono in attesa; verranno riprovate.':'Some operations are pending and will be retried.');
          else this.accountSyncNotice.set('');
          if(report.completed) await this.refreshArchive();
          if(this.destroyed || epoch!==this.accountEpoch) return;
        } else if(reconciliation.kind!=='not_available') {this.accountNextDelay=60_000;this.accountSyncNotice.set(this.locale()==='it'?'Operazioni in attesa non verificate.':'Pending operations could not be verified.');}
      }
      const result=await accountOperation(operation);
      if(this.destroyed || epoch!==this.accountEpoch) return;
      if(result.kind==='not_available') {this.accountCreateIssues.set([]);this.accountCanCreate.set(false);this.accountCanManage.set(false);this.accountState.set('not_available');this.accountCharts.set([]);this.accountSynced.set(false);this.accountConflicts.set([]);this.accountConflictReview.set(null);this.accountImportNotice.set('');this.accountImportIssues.set([]);this.suspendAccountForm();this.accountSavedForm.set(null);this.clearOwnedArchiveView();this.clearAccountView();return;}
      if(result.kind==='failure') {
        this.accountError.set(result.reason);
        if(operation==='sync') this.clearAccountView();
        if(result.reason==='authorization' || result.reason==='denied') {this.accountCreateIssues.set([]);this.accountCanCreate.set(false);this.accountCanManage.set(false);this.accountState.set('idle');this.accountCharts.set([]);this.accountSynced.set(false);this.accountConflicts.set([]);this.accountConflictReview.set(null);this.pendingAcceptRemote.set(null);this.pendingConflictMerge.set(null);this.accountInboundConflicts.set([]);this.accountInboundNotice.set('');this.accountImportNotice.set('');this.accountImportIssues.set([]);this.suspendAccountForm();this.accountSavedForm.set(null);this.clearOwnedArchiveView();this.clearAccountView();}
        return;
      }
      this.accountState.set(result.status==='synced'?'connected':result.status);
      if(result.status==='connected' || result.status==='synced') {
        const [available,manage]=await Promise.all([accountCreate(null),accountDelete({operation:'probe'})]);
        if(this.destroyed || epoch!==this.accountEpoch) return;
        this.accountCanCreate.set(available==='available');
        this.accountCanManage.set(manage==='available');
        if(!document.hidden && !this.formDraftQueue) await this.refreshAccountForm(epoch);
        if(this.destroyed || epoch!==this.accountEpoch) return;
      } else {this.accountCanCreate.set(false);this.accountCanManage.set(false);}
      if(result.status==='synced' && !document.hidden) {
        this.accountCharts.set(result.charts);
        const inbound=await accountApplySnapshot(this.activeArchiveId());
        if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
        if(inbound.kind==='ready') {
          const report=inbound.report,remaining=new Map(this.accountInboundConflicts().map(item=>[item.chartId,item]));
          for(const id of report.verified) remaining.delete(id);
          for(const item of report.unresolved) remaining.set(item.chartId,item);
          this.accountInboundConflicts.set([...remaining.values()]);
          if(report.updatedIds.includes(this.activeArchiveId() ?? '')) {this.activeArchiveId.set(null);this.activeArchiveBaseline=null;}
          if(report.updatedIds.includes(this.archivedOverlayId())) {this.archivedOverlayId.set('');this.overlay.set(null);}
          if(report.interrupted) {this.accountNextDelay=60_000;this.accountInboundNotice.set(this.locale()==='it'?'Controllo dei temi online interrotto: verrà riprovato.':'Online chart verification was interrupted and will retry.');}
          else if(report.unresolved.length || report.unresolvedTruncated || remaining.size) this.accountInboundNotice.set(this.locale()==='it'?'Alcuni temi richiedono un confronto: le copie locali sono conservate.':'Some charts need comparison; local copies are retained.');
          else if(report.blocked) this.accountInboundNotice.set(this.locale()==='it'?'Il confronto dei temi collegati richiede il permesso di scrittura.':'Linked-chart verification needs write permission.');
          else if(report.protected) this.accountInboundNotice.set(this.locale()==='it'?'Il tema aperto è protetto da aggiornamenti automatici mentre lo modifichi.':'The open chart is protected from automatic updates while you edit it.');
          else this.accountInboundNotice.set('');
          if(report.more && !report.interrupted && this.accountNextDelay!==60_000) this.accountNextDelay=45_000;
          if(report.updated || report.verified.length) await this.refreshArchive();
          if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
        } else if(inbound.kind!=='not_available') {
          this.accountNextDelay=60_000;this.accountInboundNotice.set(this.locale()==='it'?'Impossibile verificare le modifiche online.':'Unable to verify online changes.');
          // A lost IPC response may follow a completed local commit.
          await this.refreshArchive();
          if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
        }
        if(this.accountCanCreate()) {
          const currentSession=await accountFormDraftRead();
          if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
          const imported=currentSession.kind==='ready' ? await accountImportSnapshot(currentSession.state.binding) : {kind:'unavailable' as const};
          if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
          if(imported.kind==='ready') {
            const current=new Set(result.charts.map(chart=>chart.id));
            const issues=new Map(this.accountImportIssues().filter(issue=>current.has(issue.remoteId)).map(issue=>[issue.remoteId,issue]));
            for(const id of imported.report.linked) issues.delete(id);
            for(const item of imported.report.imported) issues.delete(item.remoteId);
            for(const issue of imported.report.issues) issues.set(issue.remoteId,issue);
            this.accountImportIssues.set([...issues.values()]);
            if(imported.report.interruption==='archive_full') {this.accountNextDelay=Math.min(this.accountNextDelay,300_000);this.accountImportNotice.set(this.locale()==='it'?'Archivio pieno: libera spazio nell’archivio per continuare l’importazione.':'Archive full: free library space to continue importing.');}
            else if(imported.report.interrupted) {this.accountNextDelay=60_000;this.accountImportNotice.set(this.locale()==='it'?'Importazione interrotta: verrà riprovata.':'Import was interrupted and will retry.');}
            else if(imported.report.more) {this.accountNextDelay=60_000;this.accountImportNotice.set(this.locale()==='it'?'Importazione dei temi online in corso.':'Importing online charts.');}
            else if(issues.size) this.accountImportNotice.set(this.locale()==='it'?'Alcuni temi online non possono essere importati automaticamente.':'Some online charts cannot be imported automatically.');
            else this.accountImportNotice.set('');
            if(imported.report.imported.length || imported.report.interrupted) await this.refreshArchive();
          } else if(imported.kind!=='not_available') {
            this.accountNextDelay=60_000;
            this.accountImportNotice.set(imported.kind==='pending_creates' ?
              (this.locale()==='it'?'Importazione in attesa della conferma delle creazioni precedenti.':'Import waits for confirmation of earlier creates.') :
              (this.locale()==='it'?'Importazione non verificata: verrà riprovata.':'Import could not be verified and will retry.'));
            // A lost response can follow a committed import.
            await this.refreshArchive();
          }
          if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
        } else {this.accountImportNotice.set('');this.accountImportIssues.set([]);}
        this.accountSynced.set(true);
      }
      else if(result.status!=='connected') {this.accountCreateIssues.set([]);this.accountCharts.set([]);this.accountSynced.set(false);this.accountConflicts.set([]);this.accountConflictReview.set(null);this.pendingAcceptRemote.set(null);this.pendingConflictMerge.set(null);this.accountInboundConflicts.set([]);this.accountInboundNotice.set('');this.accountImportNotice.set('');this.accountImportIssues.set([]);this.suspendAccountForm();this.accountSavedForm.set(null);this.clearOwnedArchiveView();this.clearAccountView();}
      if(result.status==='connected' && operation!=='sync') this.scheduleAccountSync(1000);
      if(result.status==='resume_available' && (operation==='status' || operation==='sync') && !document.hidden) queueMicrotask(()=>{
        if(!this.destroyed && !document.hidden && this.accountState()==='resume_available' && !this.accountBusy()) void this.accountAction('resume');
      });
    } finally {if(!this.destroyed && epoch===this.accountEpoch) this.accountBusy.set(false);}
  }
  async sendAccountChart(chart:SavedChartV1):Promise<void> {
    if(this.accountBusy() || this.archiveBusy() || !this.accountCanCreate() || this.accountState()!=='connected' ||
       this.pendingAccountCreate()!==chart.id || document.hidden || this.tab()!=='archive') return;
    const state=this.archiveState();
    if(state?.kind!=='ready' || !state.charts.includes(chart)) return;
    const it=this.locale()==='it';
    let plan;
    try {plan=planAccountChartCreate(chart,newChartId(),{validChartRecord,instantToCivilExact,civilTimeToUtc});}
    catch {this.accountCreateNotice.set(it?'Impossibile preparare l’invio.':'Unable to prepare the upload.');return;}
    if(plan.kind!=='ready') {
      const reason=plan.kind==='ambiguous' ? (it?'L’ora ripetuta non può ancora essere salvata online senza perdere informazioni.':'A repeated local time cannot yet be saved online without losing information.') :
        plan.kind==='subsecond' ? (it?'Il server non conserva i millisecondi: modifica il tema prima di inviarlo.':'The server cannot preserve milliseconds; edit the chart before uploading.') :
        plan.kind==='place_too_long' ? (it?'Il nome del luogo supera il limite online.':'The place name exceeds the online limit.') :
        (it?'I dati del tema non sono compatibili con il salvataggio online.':'These chart details cannot be saved online.');
      this.accountCreateNotice.set(reason);return;
    }
    const epoch=++this.accountEpoch;this.accountBusy.set(true);this.accountCreateNotice.set('');
    const {id,name,utcIso,timeZone,latMicro,lngMicro,placeName}=chart;
    try {
      const result=await accountCreate({chart:{id,name,utcIso,timeZone,latMicro,lngMicro,placeName},payload:plan.payload});
      if(this.destroyed || epoch!==this.accountEpoch) return;
      if(result==='created') {this.accountCreateIssues.update(items=>items.filter(item=>item.chartId!==id));this.pendingAccountCreate.set(null);this.accountSynced.set(false);this.accountCharts.set([]);
        this.accountCreateNotice.set(it?'Tema inviato. Aggiorna i temi dell’account per visualizzarlo.':'Chart sent. Refresh account charts to see it.');}
      else if(isCreateIssueReason(result)) {this.accountCreateIssues.update(items=>[...items.filter(item=>item.chartId!==id),{chartId:id,reason:result}]);this.accountCreateNotice.set(this.createIssueMessage(result));}
      else if(result==='sync_unconfirmed') this.accountCreateNotice.set(it?'Invio non confermato. Riprova: verrà riutilizzata la stessa operazione.':'Upload unconfirmed. Retry to reuse the same operation.');
      else if(result==='sync_conflict') this.accountCreateNotice.set(it?'Il tema è cambiato oppure è già collegato. Ricarica l’archivio.':'The chart changed or is already linked. Reload the archive.');
      else if(result==='authorization') {this.accountCanCreate.set(false);this.accountCreateNotice.set(it?'Permesso di creazione non disponibile: ricollega l’account.':'Creation permission unavailable; reconnect the account.');}
      else this.accountCreateNotice.set(it?'Impossibile inviare il tema. Controlla la connessione e riprova.':'Unable to upload the chart. Check the connection and retry.');
    } finally {if(!this.destroyed && epoch===this.accountEpoch) {this.accountBusy.set(false);this.wakeAccountSync();}}
  }
  createIssue(id:string):CreateIssue|undefined {return this.accountCreateIssues().find(item=>item.chartId===id);}
  createIssueMessage(reason:CreateIssueReason):string {
    const it=this.locale()==='it';
    const prefix=it?'L’ultimo tentativo non è stato accettato. L’operazione resta in attesa. ':'The latest attempt was rejected. The operation remains pending. ';
    switch(reason) {
      case 'create_archive_full':return prefix+(it?'Libera spazio nell’archivio online per riprovare.':'Free space in the online archive to retry.');
      case 'create_write_scope_required':return prefix+(it?'Verifica i permessi di scrittura dell’account.':'Check the account write permissions.');
      case 'create_rate_limited':return prefix+(it?'Troppi tentativi: sarà riprovata più tardi.':'Too many attempts: it will retry later.');
      case 'create_invalid_request':return prefix+(it?'I dati non sono stati accettati dal servizio.':'The service did not accept the chart data.');
      case 'create_mutation_conflict':return prefix+(it?'Serve assistenza per verificare l’operazione.':'Support is needed to verify the operation.');
    }
  }
  async deleteAccountChart(chart:SavedChartV1):Promise<void> {
    if(this.accountBusy() || this.archiveBusy() || !this.accountCanManage() || this.accountState()!=='connected' ||
       this.pendingAccountDelete()!==chart.id || document.hidden || this.tab()!=='archive') return;
    const state=this.archiveState();if(state?.kind!=='ready' || !state.charts.includes(chart)) return;
    const it=this.locale()==='it';let plan;
    try {plan=planAccountChartCreate(chart,newChartId(),{validChartRecord,instantToCivilExact,civilTimeToUtc});}
    catch {this.accountDeleteNotice.set(it?'Impossibile preparare l’eliminazione.':'Unable to prepare deletion.');return;}
    if(plan.kind!=='ready') {this.accountDeleteNotice.set(it?'I dati del tema non possono essere confrontati con quelli online.':'This chart cannot be safely compared with the online version.');return;}
    const epoch=++this.accountEpoch;this.accountBusy.set(true);this.accountDeleteNotice.set('');
    const {id,name,utcIso,timeZone,latMicro,lngMicro,placeName}=chart;
    try {
      const result=await accountDelete({operation:'delete',chart:{id,name,utcIso,timeZone,latMicro,lngMicro,placeName},baseline:plan.payload});
      if(this.destroyed || epoch!==this.accountEpoch) return;
      if(result==='deleted') {
        this.pendingAccountDelete.set(null);this.setAccountConflict(id,'delete',false);this.accountSynced.set(false);this.accountCharts.set([]);
        this.forgetDeletedChart(id);await this.refreshArchive();
        this.accountDeleteNotice.set(it?'Tema eliminato dall’account e dall’archivio.':'Chart deleted from the account and archive.');
      } else if(result==='sync_conflict') {
        this.setAccountConflict(id,'delete',true);this.accountDeleteNotice.set(it?'Eliminazione non consentita: il tema online potrebbe essere cambiato, contenere dati non mostrati o essere il tema account. Nessun dato locale è stato eliminato.':'Deletion was blocked: the online chart may have changed, contain unseen data or be the account chart. No local data was deleted.');
      } else if(result==='sync_unconfirmed') {
        this.uncertainArchiveDelete=id;await this.refreshArchive();
        const current=this.archiveState();
        if(current?.kind==='ready' && !current.charts.some(item=>item.id===id)) {
          this.pendingAccountDelete.set(null);this.accountSynced.set(false);this.accountCharts.set([]);
          this.accountDeleteNotice.set(it?'Tema eliminato dall’account e dall’archivio.':'Chart deleted from the account and archive.');
        } else this.accountDeleteNotice.set(it?'Eliminazione non confermata. Riprova: verrà riutilizzata la stessa operazione.':'Deletion unconfirmed. Retry to reuse the same operation.');
      } else if(result==='not_linked') this.accountDeleteNotice.set(it?'Questo tema locale non è collegato a questo account.':'This local chart is not linked to this account.');
      else if(result==='authorization') {this.accountCanManage.set(false);this.accountDeleteNotice.set(it?'Permesso di gestione non disponibile.':'Management permission unavailable.');}
      else this.accountDeleteNotice.set(it?'Impossibile completare l’eliminazione. Riprova.':'Unable to complete deletion. Please retry.');
    } finally {if(!this.destroyed && epoch===this.accountEpoch) {this.accountBusy.set(false);this.wakeAccountSync();}}
  }
  async keepAccountDeleteConflict(id:string):Promise<void> {
    if(this.accountBusy() || this.archiveBusy() || document.hidden || this.accountState()!=='connected' || this.pendingKeepDelete()!==id || !this.hasAccountConflict(id,'delete') || !this.accountCanManage()) return;
    const epoch=++this.accountEpoch;this.accountBusy.set(true);
    try {
      const result=await accountDelete({operation:'keep',chart_id:id});
      if(this.destroyed || epoch!==this.accountEpoch) return;
      if(result==='kept') {this.setAccountConflict(id,'delete',false);this.pendingKeepDelete.set(null);this.pendingAccountDelete.set(null);this.accountSynced.set(false);this.accountCharts.set([]);
        this.accountInboundConflicts.update(items=>items.filter(item=>item.chartId!==id));await this.refreshArchive();
        this.accountDeleteNotice.set(this.locale()==='it'?'Copia locale separata conservata; nessuna modifica inviata online.':'A separate local copy was retained; no online change was sent.');}
      else if(result==='sync_unconfirmed') {await this.refreshArchive();this.accountDeleteNotice.set(this.locale()==='it'?'Esito non confermato: verifica la copia nell’archivio.':'Outcome unconfirmed: check the copy in the library.');}
      else this.accountDeleteNotice.set(this.locale()==='it'?'Impossibile conservare la scelta. Riprova.':'Unable to retain the choice. Retry.');
    } finally {if(!this.destroyed && epoch===this.accountEpoch) {this.accountBusy.set(false);this.wakeAccountSync();}}
  }
  private async showAccountUpdateResult(result:AccountUpdateStatus,id:string):Promise<void> {
    const it=this.locale()==='it';
    if(result==='updated') {
      this.setAccountConflict(id,'update',false);this.accountSynced.set(false);this.accountCharts.set([]);
      this.accountUpdateNotice.set(it?'Modifica sincronizzata.':'Change synchronized.');
    } else if(result==='update_conflict') {
      this.setAccountConflict(id,'update',true);
      this.accountUpdateNotice.set(it?'La versione online è cambiata. La bozza resta conservata: puoi mantenerla come tema locale separato.':'The online version changed. Your draft is retained: you can keep it as a separate local chart.');
    } else if(result==='kept') {
      this.setAccountConflict(id,'update',false);this.accountSynced.set(false);this.accountCharts.set([]);
      this.accountConflictReview.set(null);this.pendingAcceptRemote.set(null);this.pendingConflictMerge.set(null);
      if(this.activeArchiveId()===id) {this.activeOwnedChart=false;this.accountViewActive=false;}
      this.accountInboundConflicts.update(items=>items.filter(item=>item.chartId!==id));
      this.accountUpdateNotice.set(it?'Bozza conservata come tema locale separato. Il tema online resta disponibile nell’account.':'Draft retained as a separate local chart. The online chart remains in your account.');
    } else if(result==='not_pending') this.accountUpdateNotice.set(it?'Nessuna modifica in attesa per questo tema.':'No pending change for this chart.');
    else if(result==='sync_conflict') this.accountUpdateNotice.set(it?'È già presente un’operazione incompatibile: riprova la modifica precedente dall’archivio.':'Another operation is pending: retry the previous change from the library.');
    else if(result==='not_linked') this.accountUpdateNotice.set(it?'Questo tema non è collegato a questo account.':'This chart is not linked to this account.');
    else this.accountUpdateNotice.set(it?'Modifica non confermata: controlla l’account e usa «Riprova modifica» nell’archivio.':'Change unconfirmed: check the account and use “Retry change” in the library.');
    const archive=await this.privateArchiveOperation({operation:'list'});this.archiveState.set(archive);
  }
  async retryAccountUpdate(id:string):Promise<void> {
    if(this.accountBusy() || this.archiveBusy() || !this.accountCanCreate() || this.accountState()!=='connected') return;
    this.accountBusy.set(true);this.accountUpdateNotice.set('');
    try {await this.showAccountUpdateResult(await accountUpdate({operation:'retry',chart_id:id}),id);}
    finally {this.accountBusy.set(false);this.wakeAccountSync();}
  }
  inboundConflict(id:string):InboundConflict|undefined {return this.accountInboundConflicts().find(item=>item.chartId===id);}
  importIssue(id:string):AccountImportIssue|undefined {return this.accountImportIssues().find(item=>item.remoteId===id);}
  hasAccountConflict(id:string,kind:SyncConflict['kind']):boolean {return this.accountConflicts().some(item=>item.chartId===id && item.kind===kind);}
  private setAccountConflict(id:string,kind:SyncConflict['kind'],present:boolean):void {
    this.accountConflicts.update(items=>updateConflictList(items,id,kind,present));
  }
  async keepMissingChart(id:string):Promise<void> {
    const item=this.inboundConflict(id);
    if(this.accountBusy() || this.archiveBusy() || this.accountState()!=='connected' || document.hidden ||
      this.pendingKeepMissing()!==id || !item || item.reason!=='missing') return;
    const epoch=++this.accountEpoch;this.accountBusy.set(true);
    try {
      const result=await accountKeepMissing(id,item.remoteId);
      if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
      this.pendingKeepMissing.set(null);
      if(result==='kept') {
        this.accountInboundConflicts.update(items=>items.filter(current=>current.chartId!==id));
        if(this.activeArchiveId()===id) {this.activeOwnedChart=false;this.accountViewActive=false;}
        this.accountInboundNotice.set(this.locale()==='it'?'Tema conservato sul dispositivo e scollegato dall’account.':'Chart retained on the device and unlinked from the account.');
      } else this.accountInboundNotice.set(this.locale()==='it'?'Scelta non confermata: aggiorna l’archivio e verifica lo stato del tema.':'Choice unconfirmed: refresh the library and check the chart status.');
      await this.refreshArchive();
    } finally {if(!this.destroyed && epoch===this.accountEpoch) {this.accountBusy.set(false);this.wakeAccountSync();}}
  }
  inboundRemote(id:string):AccountChart|undefined {
    const conflict=this.inboundConflict(id);return conflict && this.accountSynced()?this.accountCharts().find(item=>item.id===conflict.remoteId):undefined;
  }
  async keepAccountUpdateConflict(id:string):Promise<void> {
    if(this.accountBusy() || this.archiveBusy() || !this.hasAccountConflict(id,'update')) return;
    const epoch=++this.accountEpoch;this.accountBusy.set(true);
    try {const result=await accountUpdate({operation:'keep',chart_id:id});if(!this.destroyed && epoch===this.accountEpoch) await this.showAccountUpdateResult(result,id);}
    finally {if(!this.destroyed && epoch===this.accountEpoch) {this.accountBusy.set(false);this.wakeAccountSync();}}
  }
  async reviewAccountConflict(id:string):Promise<void> {
    if(this.accountBusy() || this.archiveBusy() || !this.hasAccountConflict(id,'update') || this.accountState()!=='connected' || document.hidden) return;
    const epoch=++this.accountEpoch;this.accountBusy.set(true);this.accountConflictReview.set(null);this.pendingAcceptRemote.set(null);this.pendingConflictMerge.set(null);
    try {
      const fresh=await accountOperation('sync');
      if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
      if(fresh.kind!=='ready' || fresh.status!=='synced') {this.accountUpdateNotice.set(this.locale()==='it'?'Impossibile aggiornare la versione online.':'Unable to refresh the online version.');return;}
      this.accountCharts.set(fresh.charts);this.accountSynced.set(true);
      const result=await accountConflictView(id);
      if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
      if(result.kind==='ready') {this.accountConflictReview.set(result.view);this.pendingConflictMerge.set(null);this.conflictNameChoice.set('local');this.conflictTimeChoice.set('local');this.conflictPlaceChoice.set('local');this.accountUpdateNotice.set('');}
      else this.accountUpdateNotice.set(this.locale()==='it'?'Impossibile aprire il confronto.':'Unable to open the comparison.');
    } finally {if(!this.destroyed && epoch===this.accountEpoch) this.accountBusy.set(false);}
  }
  async acceptAccountRemote(id:string):Promise<void> {
    const view=this.accountConflictReview();
    if(this.accountBusy() || this.archiveBusy() || !view || view.chartId!==id || this.pendingAcceptRemote()!==id || this.accountState()!=='connected' || document.hidden) return;
    const epoch=++this.accountEpoch;this.accountBusy.set(true);
    try {
      const result=await accountAcceptRemote(id,view.reviewToken);
      if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
      if(result==='accepted') {
        this.setAccountConflict(id,'update',false);this.accountConflictReview.set(null);this.pendingAcceptRemote.set(null);this.pendingConflictMerge.set(null);
        if(!view.remote) this.forgetDeletedChart(id);
        else {
          if(this.activeArchiveId()===id) {this.activeArchiveId.set(null);this.activeArchiveBaseline=null;}
          if(this.archivedOverlayId()===id) {this.archivedOverlayId.set('');this.overlay.set(null);}
        }
        this.accountInboundConflicts.update(items=>items.filter(item=>item.chartId!==id));
        this.accountUpdateNotice.set(view.remote ? (this.locale()==='it'?'Versione online adottata.':'Online version adopted.') :
          (this.locale()==='it'?'Eliminazione online accettata; bozza locale rimossa.':'Online deletion accepted; local draft removed.'));
      } else if(result==='review_changed') {
        this.accountConflictReview.set(null);this.pendingAcceptRemote.set(null);this.pendingConflictMerge.set(null);
        this.accountUpdateNotice.set(this.locale()==='it'?'La versione online è cambiata: confronta di nuovo prima di scegliere.':'The online version changed; compare again before choosing.');
      } else if(result==='unsupported') this.accountUpdateNotice.set(this.locale()==='it'?'La versione online non è rappresentabile senza perdere dati; conserva la bozza locale.':'The online version cannot be represented without losing data; keep the local draft.');
      else if(result==='remote_missing') this.accountUpdateNotice.set(this.locale()==='it'?'Il tema online non è più disponibile; la bozza è conservata.':'The online chart is no longer available; the draft is retained.');
      else this.accountUpdateNotice.set(this.locale()==='it'?'Esito non confermato: ricarica l’archivio e confronta di nuovo.':'Outcome unconfirmed: reload the archive and compare again.');
      await this.refreshArchive();
      if(result==='sync_unconfirmed' && !this.destroyed && epoch===this.accountEpoch && !document.hidden) {
        const remaining=await accountConflictView(id);
        if(!this.destroyed && epoch===this.accountEpoch && remaining.kind==='not_conflict') {
          this.setAccountConflict(id,'update',false);this.accountConflictReview.set(null);this.pendingAcceptRemote.set(null);
          this.accountUpdateNotice.set(this.locale()==='it'?'Nessun conflitto in attesa: verifica i dati nell’archivio.':'No conflict remains pending; check the library.');
        }
      }
    } finally {if(!this.destroyed && epoch===this.accountEpoch) {this.accountBusy.set(false);this.wakeAccountSync();}}
  }
  setConflictChoice(field:'name'|'time'|'place',value:string):void {
    if(value!=='local' && value!=='remote') return;
    if(field==='name') this.conflictNameChoice.set(value);else if(field==='time') this.conflictTimeChoice.set(value);else this.conflictPlaceChoice.set(value);
    this.pendingConflictMerge.set(null);this.pendingAcceptRemote.set(null);
  }
  async mergeAccountConflict(id:string):Promise<void> {
    const view=this.accountConflictReview();
    if(this.accountBusy() || this.archiveBusy() || !view || view.chartId!==id || !view.remote || this.pendingConflictMerge()!==id || this.accountState()!=='connected' || document.hidden) return;
    let plan;
    try {plan=planConflictMerge(view,{name:this.conflictNameChoice(),time:this.conflictTimeChoice(),place:this.conflictPlaceChoice()},newChartId(),{
      resolve:civilTimeToUtc,plan:(chart,mutation)=>planAccountChartCreate(chart,mutation,{validChartRecord,instantToCivilExact,civilTimeToUtc})});}
    catch {this.accountUpdateNotice.set(this.locale()==='it'?'Impossibile preparare la scelta.':'Unable to prepare the choice.');return;}
    if(plan.kind!=='ready') {this.accountUpdateNotice.set(plan.kind==='ambiguous' ? (this.locale()==='it'?'L’ora online è ambigua e non può essere combinata automaticamente.':'The online time is ambiguous and cannot be merged automatically.') :
      (this.locale()==='it'?'I dati scelti non sono rappresentabili senza perdita.':'The chosen data cannot be represented without loss.'));return;}
    const epoch=++this.accountEpoch;this.accountBusy.set(true);
    try {
      const result=await accountMergeConflict({chartId:id,reviewToken:view.reviewToken,chart:plan.chart,payload:plan.payload});
      if(this.destroyed || epoch!==this.accountEpoch || document.hidden) return;
      if(result==='queued') {
        this.setAccountConflict(id,'update',false);this.accountConflictReview.set(null);this.pendingConflictMerge.set(null);this.pendingAcceptRemote.set(null);
        if(this.activeArchiveId()===id) {this.activeArchiveId.set(null);this.activeArchiveBaseline=null;}
        if(this.archivedOverlayId()===id) {this.archivedOverlayId.set('');this.overlay.set(null);}
        this.accountInboundConflicts.update(items=>items.filter(item=>item.chartId!==id));
        this.accountUpdateNotice.set(this.locale()==='it'?'Scelta salvata e in attesa di sincronizzazione.':'Selection saved and awaiting synchronization.');
      } else if(result==='review_changed') {
        this.accountConflictReview.set(null);this.pendingConflictMerge.set(null);
        this.accountUpdateNotice.set(this.locale()==='it'?'La versione online è cambiata: confronta di nuovo prima di scegliere.':'The online version changed; compare again before choosing.');
      } else this.accountUpdateNotice.set(this.locale()==='it'?'Scelta non confermata: la bozza rimane protetta. Ricarica e verifica.':'Selection unconfirmed: the draft remains protected. Reload and check.');
      await this.refreshArchive();
      if(result==='sync_unconfirmed' && !this.destroyed && epoch===this.accountEpoch && !document.hidden) {
        const remaining=await accountConflictView(id);
        if(!this.destroyed && epoch===this.accountEpoch && remaining.kind==='not_conflict') {
          this.setAccountConflict(id,'update',false);this.accountConflictReview.set(null);this.pendingConflictMerge.set(null);
          this.accountUpdateNotice.set(this.locale()==='it'?'La scelta potrebbe essere in attesa: verifica lo stato nell’archivio.':'The selection may be pending; check its status in the library.');
        }
      }
    } finally {if(!this.destroyed && epoch===this.accountEpoch) {this.accountBusy.set(false);this.wakeAccountSync();}}
  }
  private clearAccountView():void {
    if(!this.accountViewActive) return;
    this.accountViewActive=false;this.accountViewSource=null;this.pauseLiveSky();this.chartResult.set(null);this.chartName.set('');
    this.chartUtc.set('');this.chartPlace=null;this.navigationBase.set(null);this.overlay.set(null);
    this.activeArchiveId.set(null);this.newChartBackup=null;this.fixedStarsSnapshot.set(null);
    this.activeArchiveBaseline=null;this.activeOwnedChart=false;
    this.synodSnapshot.set(null);this.previousNewMoonSnapshot.set(null);
    this.pendingSkyStep.set(null);this.closeRelocation();this.relocationLatitude='';this.relocationLongitude='';
    this.relocationZone='';this.relocationLabel='';this.relocationQuery.set('');
    if(this.tab()!=='new-chart') {this.chartInputName='';this.sessionName='';this.utc='';this.latitude='';this.longitude='';this.placeQuery.set('');this.chosenPlace=null;}
  }
  private async refreshAccountForm(epoch:number):Promise<void> {
    const result=await accountFormDraftRead();
    if(this.destroyed || document.hidden || epoch!==this.accountEpoch || this.formDraftQueue) return;
    if(result.kind==='ready') {this.accountSavedForm.set(result.state.draft ? result.state : null);this.accountFormStatus.set('idle');}
    else {this.accountSavedForm.set(null);if(result.kind!=='not_available') this.accountFormStatus.set('unavailable');}
  }
  private formSnapshot(source:string):AccountFormDraft {
    const saved=this.chartPlace;
    const originalPlace:Place|null=saved && this.placeQuery()===saved.label && this.timezone===saved.zone &&
      Number(this.latitude)===Number(saved.latitude) && Number(this.longitude)===Number(saved.longitude)
      ? {id:0,name:saved.label,latitude:Number(saved.latitude),longitude:Number(saved.longitude),country:'',countryName:'',region:'',zone:saved.zone,population:0} : null;
    return {sourceChartId:source,name:this.chartInputName,utc:this.utc,timeZone:this.timezone,occurrence:this.occurrence,
      latitude:this.latitude,longitude:this.longitude,placeQuery:this.placeQuery(),place:this.chosenPlace ?? originalPlace};
  }
  private makeFormQueue(state:AccountFormDraftState):AccountFormDraftQueue {
    let queue:AccountFormDraftQueue;
    queue=new AccountFormDraftQueue(state,{read:accountFormDraftRead,commit:accountFormDraftCommit},status=>{
      if(this.formDraftQueue===queue && !this.destroyed) this.accountFormStatus.set(status);
    });
    return queue;
  }
  queueAccountForm():void {
    if(this.formDraftQueue && this.formDraftSource && this.tab()==='new-chart') this.formDraftQueue.enqueue(this.formSnapshot(this.formDraftSource));
  }
  isAccountForm():boolean {return this.formDraftSource!==null;}
  canCreateAccountForm():boolean {return this.accountViewActive && this.accountViewSource!==null && this.accountState()==='connected';}
  hasFormQueue():boolean {return this.formDraftQueue!==null;}
  async retryAccountForm():Promise<void> {
    const queue=this.formDraftQueue;
    if(!queue || this.accountBusy() || this.accountState()!=='connected' || document.hidden || this.accountFormStatus()!=='blocked') return;
    this.queueAccountForm();this.accountBusy.set(true);
    try {
      const saved=await queue.retry();
      if(this.destroyed || this.formDraftQueue!==queue) return;
      if(saved && !this.formDraftSource) {queue.close();this.formDraftQueue=null;this.accountFormStatus.set('idle');void this.refreshAccountForm(this.accountEpoch);}
    } finally {if(!this.destroyed) this.accountBusy.set(false);}
  }
  abandonUnconfirmedForm():void {
    if(!this.pendingAbandonForm() || this.accountFormStatus()!=='blocked' || !this.formDraftQueue) return;
    this.formDraftQueue.close();this.formDraftQueue=null;this.formDraftSource=null;this.pendingAbandonForm.set(false);
    this.accountFormStatus.set('idle');this.newChartBackup=null;this.chartInputName='';this.utc='';this.timezone='UTC';this.occurrence='';
    this.latitude='';this.longitude='';this.placeQuery.set('');this.chosenPlace=null;this.tab.set('archive');
    if(!document.hidden && this.accountState()==='connected') void this.refreshAccountForm(this.accountEpoch);
  }
  private async beginAccountFormCopy(source:string,invalidTime:boolean):Promise<void> {
    if(this.accountBusy() || this.accountState()!=='connected' || document.hidden || this.formDraftQueue) return;
    const epoch=++this.accountEpoch;this.accountBusy.set(true);this.accountFormStatus.set('loading');
    try {
      const current=await accountFormDraftRead();
      if(this.destroyed || document.hidden || epoch!==this.accountEpoch || this.accountViewSource!==source) return;
      if(current.kind!=='ready') {this.accountFormStatus.set('unavailable');return;}
      if(current.state.draft) {this.accountSavedForm.set(current.state);this.accountFormStatus.set('idle');this.tab.set('archive');return;}
      const initial=this.formSnapshot(source),queue=this.makeFormQueue(current.state);this.formDraftQueue=queue;queue.enqueue(initial);
      const saved=await queue.flush();
      if(this.destroyed || document.hidden || epoch!==this.accountEpoch || this.accountViewSource!==source) {
        if(this.formDraftQueue===queue) {queue.close();this.formDraftQueue=null;}return;
      }
      if(!saved) {queue.close();this.formDraftQueue=null;this.accountFormStatus.set('blocked');return;}
      if(JSON.stringify(this.formSnapshot(source))!==JSON.stringify(initial)) {
        queue.close();this.formDraftQueue=null;this.accountFormStatus.set('blocked');void this.refreshAccountForm(epoch);return;
      }
      this.formDraftSource=source;this.chosenPlace=initial.place;this.showNewChart(true);
      if(this.tab()!=='new-chart') {queue.close();this.formDraftQueue=null;this.formDraftSource=null;void this.refreshAccountForm(epoch);return;}
      if(invalidTime) {this.timeError.set('nonexistent');setTimeout(()=>document.getElementById('chart-civil-time')?.focus());}
    } finally {if(!this.destroyed && epoch===this.accountEpoch) this.accountBusy.set(false);}
  }
  private suspendAccountForm():void {
    if(!this.formDraftSource || !this.formDraftQueue) return;
    this.queueAccountForm();const queue=this.formDraftQueue;this.formDraftSource=null;
    this.chartInputName='';this.utc='';this.timezone='UTC';this.occurrence='';this.latitude='';this.longitude='';
    this.placeQuery.set('');this.chosenPlace=null;this.newChartBackup=null;this.tab.set('archive');
    void queue.flush().then(saved=>{
      if(this.formDraftQueue!==queue || this.destroyed) return;
      if(saved) {queue.close();this.formDraftQueue=null;this.accountFormStatus.set('idle');
        if(!document.hidden && this.accountState()==='connected') void this.refreshAccountForm(this.accountEpoch);}
      else this.accountFormStatus.set('blocked');
    });
  }
  resumeAccountForm():void {
    const state=this.accountSavedForm(),draft=state?.draft;
    if(!state || !draft || this.accountBusy() || this.formDraftQueue || this.accountState()!=='connected' || document.hidden) return;
    this.showNewChart(false);
    if(this.tab()!=='new-chart') return;
    this.formDraftQueue=this.makeFormQueue(state);this.formDraftSource=draft.sourceChartId;
    this.chartInputName=draft.name;this.utc=draft.utc;this.timezone=draft.timeZone;this.occurrence=draft.occurrence;
    this.latitude=draft.latitude;this.longitude=draft.longitude;this.placeQuery.set(draft.placeQuery);this.chosenPlace=draft.place;
    this.accountSavedForm.set(null);this.pendingDiscardForm.set(false);this.accountFormStatus.set('saved');
  }
  async discardAccountForm():Promise<void> {
    const state=this.accountSavedForm();
    if(!state || !this.pendingDiscardForm() || this.accountBusy() || this.formDraftQueue || this.accountState()!=='connected' || document.hidden) return;
    const epoch=++this.accountEpoch;this.accountBusy.set(true);this.accountFormStatus.set('saving');
    try {
      let result=await accountFormDraftCommit(state.revision,null,state.binding);
      if(this.destroyed || document.hidden || epoch!==this.accountEpoch) return;
      if(result.kind==='unconfirmed') {
        const observed=await accountFormDraftRead();
        if(this.destroyed || document.hidden || epoch!==this.accountEpoch) return;
        if(observed.kind==='ready' && observed.state.binding===state.binding && observed.state.revision===state.revision+1 && observed.state.draft===null) result=observed;
      }
      if(result.kind==='ready' && result.state.revision===state.revision+1 && result.state.draft===null) {
        this.accountSavedForm.set(null);this.pendingDiscardForm.set(false);this.accountFormStatus.set('idle');
      } else {this.pendingDiscardForm.set(false);this.accountFormStatus.set('blocked');}
    } finally {if(!this.destroyed && epoch===this.accountEpoch) this.accountBusy.set(false);}
  }
  async openAccountChart(chart:AccountChart,occurrence:''|'earlier'|'later'=''):Promise<void> {
    if(this.accountBusy() || this.calculating() || this.overlayBusy() || this.archiveBusy() || this.ephemerisBusy() ||
       !this.accountSynced() || this.accountState()!=='connected' || document.hidden || this.tab()!=='archive') return;
    const epoch=++this.accountEpoch,generation=++this.startupGeneration;
    this.accountBusy.set(true);this.accountError.set(null);this.accountChartError.set(null);this.pendingAccountAmbiguity.set(null);
    let calculating=false;
    try {
      // Revalidate before calculation, and check the current account after each await.
      const opened=await prepareAccountChart(chart,occurrence,{
        sync:()=>accountOperation('sync'),resolve:civilTimeToUtc,
        current:()=>!this.destroyed && !document.hidden && epoch===this.accountEpoch && generation===this.startupGeneration &&
          this.tab()==='archive' && this.accountSynced() && this.accountState()==='connected' && this.accountCharts().includes(chart),
        calculate:request=>{this.calculating.set(true);calculating=true;this.pauseLiveSky();return calculateChart(request);},
      });
      if(opened.kind==='cancelled') return;
      if(opened.kind==='not_available') {this.accountState.set('not_available');this.accountCharts.set([]);this.accountSynced.set(false);this.accountSavedForm.set(null);this.clearOwnedArchiveView();this.clearAccountView();return;}
      if(opened.kind==='failure') {
        this.accountError.set(opened.reason);this.accountCharts.set([]);this.accountSynced.set(false);this.clearAccountView();
        if(opened.reason==='authorization' || opened.reason==='denied') {this.accountState.set('idle');this.accountSavedForm.set(null);this.clearOwnedArchiveView();this.clearAccountView();}
        return;
      }
      if(opened.kind==='status') {this.accountState.set(opened.status);this.accountCharts.set([]);this.accountSynced.set(false);if(opened.status!=='connected') {this.accountSavedForm.set(null);this.clearOwnedArchiveView();}this.clearAccountView();return;}
      this.accountCharts.set(opened.charts);
      if(opened.kind==='ambiguous') {this.pendingAccountAmbiguity.set(opened.chart);return;}
      if(opened.kind!=='ready') {this.accountChartError.set(opened.kind);return;}
      const {chart:fresh,plan,result}=opened;
      this.calculating.set(false);calculating=false;
      this.restoreSessionChart({id:0,name:fresh.name,utcIso:plan.utcIso,
        place:{zone:plan.timeZone,latitude:String(plan.latMicro/1e6),longitude:String(plan.lngMicro/1e6),label:fresh.placeName},result,house:null});
      this.sessionName=fresh.name;this.accountViewActive=true;this.accountViewSource=fresh.id;
    } finally {if(calculating) this.calculating.set(false);if(!this.destroyed && epoch===this.accountEpoch) this.accountBusy.set(false);}
  }
  accountChartErrorMessage(reason:AccountChartFailure):string {
    const it=this.locale()==='it';
    switch(reason) {
      case 'missing':return it?'Mancano ora, fuso o coordinate: il tema non può essere calcolato.':'Time, time zone or coordinates are missing; this chart cannot be calculated.';
      case 'unknown_zone':return it?'Il fuso orario del tema non è riconosciuto.':'The chart time zone is not recognized.';
      case 'nonexistent':return it?'L’ora locale non esiste nel fuso indicato.':'The local time does not exist in the specified time zone.';
      case 'changed':return it?'Il tema è cambiato online. Controlla i dati aggiornati e riprova.':'The online chart changed. Review the updated data and try again.';
      case 'calculation':return it?'Impossibile calcolare il tema: verifica i dati effemeridi.':'Unable to calculate the chart; check the ephemeris data.';
      default:return it?'I dati del tema non sono validi per il calcolo.':'The chart data is not valid for calculation.';
    }
  }
  accountErrorMessage(reason:AccountFailure):string {
    const it=this.locale()==='it';
    switch(reason) {
      case 'denied':return it?'Collegamento annullato.':'Connection cancelled.';
      case 'authorization':return it?'Sessione scaduta o autorizzazione non disponibile.':'Session expired or authorization unavailable.';
      case 'network':return it?'Connessione non disponibile. Riprova.':'Network unavailable. Try again.';
      case 'cache':return it?'Impossibile aprire la copia cifrata dei temi.':'Unable to open the encrypted chart copy.';
      case 'invalid_callback':return it?'Risposta di accesso non riconosciuta.':'Sign-in response was not recognized.';
      case 'busy':return it?'Operazione già in corso.':'An operation is already running.';
      default:return it?'Account temporaneamente non disponibile.':'Account temporarily unavailable.';
    }
  }
  readonly archiveState=signal<ArchiveResult | null>(null);
  private archivePrivacyEpoch=0;
  private activeOwnedChart=false;
  private ownedOverlayId='';
  private async privateArchiveOperation(operation:ArchiveOperation):Promise<ArchiveResult> {
    return guardArchiveResponse(()=>archiveOperation(operation),()=>this.archivePrivacyEpoch);
  }
  private clearOwnedArchiveView():void {
    ++this.archivePrivacyEpoch;
    const state=this.archiveState();
    const owned=state?.kind==='ready' ? state.charts.filter(chart=>chart.accountOwned===true) : [];
    const ids=new Set(owned.map(chart=>chart.id));
    if(ids.size) this.archiveState.set(hideAccountCharts(state));
    if(this.ownedOverlayId && this.archivedOverlayId()===this.ownedOverlayId) {this.archivedOverlayId.set('');this.overlay.set(null);}
    this.ownedOverlayId='';
    if(this.activeOwnedChart) {++this.startupGeneration;this.accountViewActive=true;this.clearAccountView();}
    if(ids.has(this.pendingArchiveDelete() ?? '')) this.pendingArchiveDelete.set(null);
  }
  readonly archiveBusy=signal(false);
  readonly pendingArchiveDelete=signal<string | null>(null);
  private uncertainArchiveDelete:string|null=null;
  readonly archiveNotice=signal<'saved'|'opened'|''>('');
  readonly archiveChartError=signal(false);
  readonly activeArchiveId=signal<string | null>(null);
  private activeArchiveBaseline:ChartRecordV1|null=null;
  readonly archiveQuery=signal('');
  readonly visibleArchive=computed(()=>{const state=this.archiveState();return state?.kind==='ready' ? filterArchive(state.charts,this.archiveQuery()) : [];});
  readonly deviceLocalCharts=computed(()=>{const state=hideAccountCharts(this.archiveState());return state?.kind==='ready' ? state.charts : [];});
  readonly pendingArchiveUpdate=signal(false);
  readonly startup=signal<StartupPreference>(DEFAULT_STARTUP);
  readonly startupBusy=signal(false);
  readonly startupSaving=signal(false);
  readonly startupStorageError=signal(false);
  readonly startupChartMissing=signal(false);
  private startupGeneration=0;
  private startupWriteVersion=0;
  private startupWriteQueue:Promise<boolean>=Promise.resolve(true);
  chartInputName='';
  private lastFailedAutosave:{signature:string; id:string}|null=null;
  private pendingArchiveSave:{signature:string; id:string}|null=null;
  private pendingElectiveSave:{signature:string; id:string}|null=null;
  readonly archivedOverlayId=signal('');
  readonly electiveOpen=signal(false);
  electiveName='';
  archiveMessage(kind:ArchiveResult['kind']):string {
    const it=this.locale()==='it';
    switch(kind) {
      case 'outcome_unknown': return it ? 'Esito non confermato: il tema potrebbe essere stato salvato o eliminato. Ricarica l’archivio per verificare.' : 'Outcome unconfirmed: the chart may have been saved or deleted. Reload the archive to check.';
      case 'archive_locked': return it ? 'Impossibile aprire l’archivio su questo dispositivo.' : 'Unable to open the archive on this device.';
      case 'archive_corrupt': return it ? 'Archivio danneggiato; i dati non sono stati modificati.' : 'Archive damaged; the data was left unchanged.';
      case 'archive_newer': return it ? 'Archivio creato da una versione più recente.' : 'Archive was created by a newer version.';
      case 'archive_full': return it ? 'Archivio pieno.' : 'Archive is full.';
      case 'archive_busy': return it ? 'Archivio in uso. Riprova tra poco.' : 'Archive is busy. Try again shortly.';
      case 'sync_locked': return it ? 'Questo tema è collegato alla sincronizzazione e non può ancora essere modificato o eliminato localmente.' : 'This chart is linked to synchronization and cannot yet be edited or deleted locally.';
      case 'invalid_request': return it ? 'Dati del tema non validi per il salvataggio.' : 'Chart data is invalid for saving.';
      case 'not_found': return it ? 'Tema non trovato nell’archivio.' : 'Chart not found in the archive.';
      case 'not_native': return it ? 'Archivio disponibile solo nell’app Android.' : 'Archive is available only in the Android app.';
      case 'archive_unavailable': case 'unavailable': return it ? 'Archivio non disponibile su questo dispositivo.' : 'Archive is unavailable on this device.';
      default:return '';
    }
  }
  async refreshArchive():Promise<void> {
    if(this.archiveBusy()) return;
    this.archiveBusy.set(true);
    try {
      const response=await this.privateArchiveOperation({operation:'list'});
      this.archiveState.set(response);
      if(response.kind==='ready') {
        const ids=[this.activeArchiveId(),this.startup().chartId,this.archivedOverlayId()].filter((id):id is string=>!!id);
        for(const id of ids) if(!response.charts.some(chart=>chart.id===id)) this.forgetDeletedChart(id);
      }
      if(response.kind==='ready' && this.uncertainArchiveDelete) {
        const id=this.uncertainArchiveDelete;
        this.uncertainArchiveDelete=null;
        if(!response.charts.some(chart=>chart.id===id)) this.forgetDeletedChart(id);
      }
    }
    finally { this.archiveBusy.set(false); }
  }
  private forgetDeletedChart(id:string):void {
    this.accountInboundConflicts.update(items=>items.filter(item=>item.chartId!==id));
    if(this.activeArchiveId()===id) {
      if(this.activeOwnedChart) {this.accountViewActive=true;this.clearAccountView();}
      else {this.activeArchiveId.set(null);this.activeArchiveBaseline=null;}
    }
    if(this.startup().chartId===id) this.setStartup('sky',null);
    if(this.archivedOverlayId()===id) {this.archivedOverlayId.set('');this.overlay.set(null);}
  }
  async saveArchivedChart():Promise<void> {
    this.pauseLiveSky();
    const result=this.chartResult(), place=this.chartPlace, utcIso=this.chartUtc();
    if(this.archiveBusy() || this.accountBusy() || this.calculating() || this.overlayBusy() || result?.kind!=='ready' || !place) return;
    let id=this.activeArchiveId();
    const activeBaseline=id && this.activeArchiveBaseline?.id===id ? this.activeArchiveBaseline : null;
    if(id && !activeBaseline) {this.accountUpdateNotice.set(this.locale()==='it'?'Riapri il tema prima di salvarlo.':'Reopen the chart before saving.');return;}
    const state=this.archiveState();
    const previous=state?.kind==='ready' ? state.charts.find(chart=>chart.id===id) : undefined;
    const previousName=previous?.name;
    const name=Array.from(this.sessionName.trim()).slice(0,80).join('') || previousName || (this.locale()==='it' ? 'Tema senza nome' : 'Untitled chart');
    const data={name,utcIso,timeZone:place.zone,latMicro:Math.round(Number(place.latitude)*1e6),
      lngMicro:Math.round(Number(place.longitude)*1e6),placeName:place.label};
    const signature=JSON.stringify(data);
    try { id ??= this.pendingArchiveSave?.signature===signature ? this.pendingArchiveSave.id : newChartId(); }
    catch { this.archiveState.set({kind:'unavailable'}); return; }
    this.pendingArchiveSave={signature,id};
    this.archiveBusy.set(true); this.archiveNotice.set('');
    try {
      const response=await this.privateArchiveOperation({operation:'save',chart:{id,...data}});
      if(response.kind==='sync_locked' && activeBaseline && this.accountCanCreate() && this.accountState()==='connected' && !this.accountBusy()) {
        const original=activeBaseline;
        const target={id,...data};
        let baseline,targetPlan;
        try {const mutation=newChartId();baseline=planAccountChartCreate(original,mutation,{validChartRecord,instantToCivilExact,civilTimeToUtc});
          targetPlan=planAccountChartCreate(target,mutation,{validChartRecord,instantToCivilExact,civilTimeToUtc});}
        catch {this.accountUpdateNotice.set('Impossibile preparare la modifica.');return;}
        if(baseline.kind!=='ready' || targetPlan.kind!=='ready') {this.accountUpdateNotice.set(this.locale()==='it'?'Dati non compatibili con la sincronizzazione.':'Chart data cannot be synchronized.');return;}
        this.accountBusy.set(true);
        try {
          const outcome=await accountUpdate({operation:'save',original,baseline:baseline.payload,draft:{chart:target,payload:targetPlan.payload}});
          await this.showAccountUpdateResult(outcome,id);
          if(outcome==='updated') {this.pendingArchiveSave=null;
            if(this.chartResult()===result && this.chartPlace===place && this.chartUtc()===utcIso) {
              this.activeArchiveBaseline=target;this.sessionName=name;this.accountViewActive=this.activeOwnedChart;this.navigationBase.set({utcIso,place:{...place},result});
            }
          }
        }
        finally {this.accountBusy.set(false);this.wakeAccountSync();}
        return;
      }
      this.archiveState.set(response);
      if(response.kind==='ready') { this.pendingArchiveSave=null;this.archiveNotice.set('saved');
        if(this.chartResult()===result && this.chartPlace===place && this.chartUtc()===utcIso) {
          this.activeArchiveId.set(id);this.activeArchiveBaseline={id,...data};this.sessionName=name;this.activeOwnedChart=false;this.accountViewActive=false;this.navigationBase.set({utcIso,place:{...place},result});
        }
      }
    } finally { this.archiveBusy.set(false); }
  }
  requestArchiveSave():void {
    if(this.activeArchiveId()) this.pendingArchiveUpdate.set(true);
    else void this.saveArchivedChart();
  }
  async confirmArchiveUpdate():Promise<void> {this.pendingArchiveUpdate.set(false);await this.saveArchivedChart();}
  openElective():void {
    if(this.runtime()==='ios' || this.calculating() || this.overlayBusy() || !this.chartPlace || this.chartResult()?.kind!=='ready') return;
    this.pauseLiveSky();
    this.electiveName=`${this.locale()==='it' ? 'Elettiva' : 'Election'} ${this.utc.replace('T',' ')}`;
    this.electiveOpen.set(true);
  }
  async saveElective():Promise<void> {
    const place=this.chartPlace, result=this.chartResult(), name=this.electiveName.trim();
    if(!name || this.archiveBusy() || this.calculating() || this.overlayBusy() || !place || result?.kind!=='ready') return;
    const data={name,utcIso:this.chartUtc(),timeZone:place.zone,latMicro:Math.round(Number(place.latitude)*1e6),
      lngMicro:Math.round(Number(place.longitude)*1e6),placeName:place.label};
    const signature=JSON.stringify(data);
    let id:string;try {id=this.pendingElectiveSave?.signature===signature ? this.pendingElectiveSave.id : newChartId();}
    catch {this.archiveState.set({kind:'unavailable'});return;}
    this.pendingElectiveSave={signature,id};
    this.archiveBusy.set(true);this.archiveNotice.set('');
    try {
      const response=await this.privateArchiveOperation({operation:'save',chart:{id,...data}});
      this.archiveState.set(response);
      if(response.kind==='ready') {this.pendingElectiveSave=null;this.electiveOpen.set(false);this.archiveNotice.set('saved');}
    } finally {this.archiveBusy.set(false);}
  }
  async openArchivedChart(chart:SavedChartV1):Promise<void> {
    if(this.ephemerisBusy() || this.archiveBusy() || this.accountBusy() || this.calculating() || this.overlayBusy()) return;
    const archive=this.archiveState();
    if(archive?.kind!=='ready' || !archive.charts.includes(chart)) return;
    const local=instantToCivilExact(Date.parse(chart.utcIso),chart.timeZone);
    if(!local) {this.archiveState.set({kind:'invalid_request'});return;}
    const generation=this.startupGeneration,privacyEpoch=this.archivePrivacyEpoch;
    this.archiveBusy.set(true); this.calculating.set(true); this.pauseLiveSky(); this.archiveNotice.set(''); this.archiveChartError.set(false);
    try {
      const result=await calculateChart({utcIso:chart.utcIso,latMicro:chart.latMicro,lngMicro:chart.lngMicro});
      if(this.destroyed || generation!==this.startupGeneration || privacyEpoch!==this.archivePrivacyEpoch) return;
      if(result.kind!=='ready') {this.archiveChartError.set(true);return;}
      this.calculating.set(false);
      this.restoreSessionChart({id:0,name:chart.name,utcIso:chart.utcIso,
        place:{zone:chart.timeZone,latitude:String(chart.latMicro/1e6),longitude:String(chart.lngMicro/1e6),label:chart.placeName},result,house:null});
      this.activeArchiveId.set(chart.id);this.activeArchiveBaseline=archiveRecord(chart);this.activeOwnedChart=chart.accountOwned===true;this.accountViewActive=this.activeOwnedChart;this.accountViewSource=this.activeOwnedChart ? chart.id : null;this.sessionName=chart.name;
      this.archiveNotice.set('opened');
    } finally {this.calculating.set(false);this.archiveBusy.set(false);}
  }
  async deleteArchivedChart(id:string):Promise<void> {
    if(this.archiveBusy() || this.pendingArchiveDelete()!==id) return;
    this.archiveBusy.set(true);this.archiveNotice.set('');
    try {
      const response=await this.privateArchiveOperation({operation:'delete',id});this.archiveState.set(response);
      if(response.kind==='ready') this.forgetDeletedChart(id);
      else if(response.kind==='outcome_unknown') this.uncertainArchiveDelete=id;
      this.pendingArchiveDelete.set(null);
    }
    finally {this.archiveBusy.set(false);}
  }
  readonly ephemeris = signal<EphemerisStatus | null>(null);
  readonly ephemerisBusy = signal(false);
  readonly ephemerisProgress = signal(0);
  readonly ephemerisResult = signal<ImportResult | ''>('');
  readonly starImportResult = signal<ImportResult | ''>('');
  readonly synodImportResult = signal<ImportResult | ''>('');
  importRecoveryMessage(kind:'busy'|'expired'):string {
    if(kind==='expired') return this.locale()==='it' ? 'Importazione scaduta per inattività. Riprova.' : 'Import expired due to inactivity. Try again.';
    return this.locale()==='it' ? 'Un’altra importazione è ancora attiva. Riprova dopo 15 minuti di inattività o riavvia l’app.' : 'Another import is still active. Retry after 15 minutes of inactivity or restart the app.';
  }
  readonly synodBusy=signal(false);
  readonly previousNewMoonBusy=signal(false);
  readonly ephemerisImportBlocked = computed(()=>this.ephemerisBusy() || this.previousNewMoonBusy() || this.fixedStarsBusy() || this.synodBusy() || this.calculating() || this.overlayBusy() || this.startupBusy() || this.liveSkyBusy());
  private readonly outdatedCharts = new WeakSet<object>();
  private readonly outdatedRevision = signal(0);
  readonly chartDataOutdated = computed(()=>{this.outdatedRevision();const chart=this.chartResult();return !!chart && this.outdatedCharts.has(chart);});
  readonly refreshChartError = signal(false);
  private markChartsOutdated():void {
    const current=this.chartResult(), base=this.navigationBase();
    if(current?.kind==='ready') this.outdatedCharts.add(current);
    if(base) this.outdatedCharts.add(base.result);
    for(const chart of this.sessionCharts()) this.outdatedCharts.add(chart.result);
    this.outdatedRevision.update(value=>value+1);
    this.overlay.set(null);this.archivedOverlayId.set('');this.mode.set('natal');
    this.refreshChartError.set(false);
  }
  async refreshCurrentChart():Promise<void> {
    const previous=this.chartResult(), place=this.chartPlace, utcIso=this.chartUtc();
    if(previous?.kind!=='ready' || !place || !this.chartDataOutdated() || this.ephemerisImportBlocked()) return;
    this.pauseLiveSky();this.stopSkyHold();this.calculating.set(true);this.refreshChartError.set(false);
    const generation=++this.startupGeneration;
    try {
      const result=await calculateChart({utcIso,latMicro:Math.round(Number(place.latitude)*1e6),lngMicro:Math.round(Number(place.longitude)*1e6)});
      if(this.destroyed || generation!==this.startupGeneration || this.chartResult()!==previous || this.chartPlace!==place || this.chartUtc()!==utcIso) return;
      if(result.kind!=='ready') {this.refreshChartError.set(true);return;}
      this.chartResult.set(result);
      this.sessionCharts.update(charts=>charts.map(chart=>chart.result===previous ? {...chart,result} : chart));
      this.selectedHouse.update(house=>result.chart.houses.find(item=>item.id===house)?.id ?? result.chart.houses[0]?.id ?? null);
      if(!result.chart.bodies.some(body=>body.id===this.selectedPlanet())) this.selectedPlanet.set(null);
      const base=this.navigationBase();if(base?.result===previous) this.navigationBase.set({...base,result});
    } finally {this.calculating.set(false);}
  }
  private ephemerisAbort?: AbortController;
  coverageDate(julianDay:number):string {
    const date = new Date((julianDay - 2_440_587.5) * 86_400_000);
    return Number.isFinite(date.getTime()) ? date.toISOString().slice(0, 10) : '—';
  }
  async refreshEphemeris():Promise<void> { this.ephemeris.set(await ephemerisStatus()); }
  async selectEphemeris(event:Event, kind:'de441'|'usno'|'chiron'|'stars'|'synods' = 'de441'):Promise<void> {
    const input = event.target as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    input.value = '';
    if (!files.length || this.ephemerisImportBlocked()) return;
    this.pauseLiveSky();this.stopSkyHold();
    const usno=kind === 'usno' ? usnoSelection(files) : null;
    if (kind === 'usno' && !usno) { this.ephemerisResult.set('missing_usno_files'); return; }
    const file=usno?.blob ?? files[0];
    this.ephemerisBusy.set(true); this.ephemerisProgress.set(0); this.ephemerisResult.set('');
    if(kind==='stars') this.starImportResult.set('');
    if(kind==='synods') this.synodImportResult.set('');
    const abort = new AbortController(); this.ephemerisAbort = abort;
    try {
      const spec=kind === 'usno' ? {kind:'usno' as const,parts:usno!.parts} : kind === 'chiron' ? {kind:'chiron' as const} : kind === 'stars' ? {kind:'stars' as const} : kind === 'synods' ? {kind:'synods' as const} : undefined;
      const result = await importEphemeris(file, abort.signal, n => this.ephemerisProgress.set(Math.round(n * 100)), undefined, spec);
      if(result==='imported' || result==='outcome_unknown') {
        if(kind==='synods') this.synodSnapshot.set(null);
        else {this.fixedStarsSnapshot.set(null);if(kind!=='stars') this.markChartsOutdated();}
      }
      if(kind==='synods') this.synodImportResult.set(result); else if(kind==='stars') this.starImportResult.set(result); else this.ephemerisResult.set(result);
      await this.refreshEphemeris();
    } finally { this.ephemerisAbort = undefined; this.ephemerisBusy.set(false); }
  }
  cancelEphemeris():void { this.ephemerisAbort?.abort(); }
  @ViewChild('relocationPanel') private relocationPanel?: ElementRef<HTMLDetailsElement>;
  readonly placeQuery = signal('');
  readonly placeResults = signal<readonly Place[]>([]);
  readonly placeError = signal(false);
  readonly placeState = signal<'idle' | 'loading' | 'ready'>('idle');
  private placeTicket = 0;
  private placeTimer: ReturnType<typeof setTimeout> | undefined;
  readonly zodiacNames = ZODIAC_NAMES;
  readonly pointLabel = pointLabel;
  readonly pointGlyph = pointGlyph;
  readonly zodiacGlyph = zodiacGlyph;
  readonly countryLabel = countryLabel;
  readonly aspectLabel = aspectLabel;
  readonly aspectSymbol = aspectSymbol;
  readonly formatOrb = formatDegreeInSign;
  readonly formatPosition = formatPosition;
  readonly selectedHouse = signal<HouseSystemId | null>(null);
  readonly effectiveHouse = computed<HouseSystemId|null>(()=>{
    const selected=this.selectedHouse(),result=this.chartResult(),comparison=this.overlay();
    if(result?.kind!=='ready' || this.mode()!=='synastry' || !comparison) return selected;
    const common=commonHouseSystems(result.chart.houses.map(h=>h.id),comparison.chart.houses.map(h=>h.id));
    return selected && common.includes(selected) ? selected : common[0] ?? null;
  });
  readonly preferredHouse = signal<HouseSystemId | null>('placido');
  readonly houseOptions:readonly {id:HouseSystemId;label:string}[]=[{id:'placido',label:'Placido'}, {id:'egizia',label:'Vehlow'}, {id:'koch',label:'Koch'}, {id:'regio-montano',label:'Regiomontano'}, {id:'porfirio',label:'Porfirio'}, {id:'CAMPANUS',label:'Campano'}, {id:'EQUAL_ASCENDANT',label:'Case uguali dall’Ascendente'}, {id:'EQUAL_MIDHEAVEN',label:'Case uguali dal Medio Cielo'}, {id:'WHOLE_SIGN',label:'Segni interi'}, {id:'WHOLE_ARIES',label:'Ariete intero'}, {id:'MERIDIAN',label:'Meridiano'}, {id:'ALCABITIUS',label:'Alcabizio'}, {id:'KRUSINSKI_PISA_GOELZER',label:'Krusinski–Pisa–Goelzer'}, {id:'AZIMUTH',label:'Azimut'}, {id:'MORINUS',label:'Morino'}, {id:'POLICH_PAGE',label:'Polich–Page'}, {id:'APC',label:'APC'}, {id:'PULLEN_SD',label:'Pullen SD'}, {id:'PULLEN_SR',label:'Pullen SR'}, {id:'SRIPATI',label:'Sripati'}, {id:'CARTER_POLI_EQUATORIAL',label:'Carter poli-equatoriale'}, {id:'SUNSHINE',label:'Sunshine'}, {id:'ALBATEGNIUS',label:'Albategnius'}];
  readonly preferencesReady=signal(false);
  readonly uiPreferencesError=signal(false);
  readonly chartPreferencesError=signal(false);
  readonly uiPreferencesSaving=signal(false);
  readonly chartPreferencesSaving=signal(false);
  private uiPreferenceVersion=0;
  private chartPreferenceVersion=0;
  private uiPreferenceQueue:Promise<boolean>=Promise.resolve(true);
  private chartPreferenceQueue:Promise<boolean>=Promise.resolve(true);
  readonly selectedPlanet = signal<string | null>(null);
  readonly inspectorRows = computed(() => {
    const result = this.chartResult();
    return result?.kind === 'ready' ? chartInspectorRows(result.chart, this.effectiveHouse()) : [];
  });
  readonly inspectorAxes = computed(() => {
    const result = this.chartResult();
    return result?.kind === 'ready' ? chartInspectorAxes(result.chart, this.effectiveHouse()) : [];
  });
  readonly chartUtc = signal('');
  readonly chartResult = signal<ChartCalculationResult | null>(null);
  readonly chartName = signal('');
  readonly chartIsSky = signal(true);
  readonly chartHeading = computed(()=>this.chartIsSky() ? (this.locale()==='it' ? 'Cielo attuale' : 'Current sky') : this.chartName() || (this.locale()==='it' ? 'Tema senza nome' : 'Untitled chart'));
  readonly chartMetadata = computed(()=>{
    this.chartResult();
    const place=this.chartPlace, time=chartHeaderTime(this.chartUtc(),place?.zone ?? '');
    const location=place ? place.label || `${place.latitude}°, ${place.longitude}°` : '';
    return [time,location].filter(Boolean).join(' · ');
  });
  readonly navigationTime = computed(()=>{this.chartResult();return chartHeaderTime(this.navigationUtc(),this.chartPlace?.zone ?? '');});
  private navigationUtc():string {return this.mode()==='transits' ? this.overlay()?.utcIso ?? '' : this.chartUtc();}
  readonly elementGroups = computed(()=>{const result=this.chartResult();return result?.kind==='ready' ? chartElements(result.chart) : [];});
  readonly showDodecatemoria = signal(false);
  readonly showWheelDodecatemoria = signal(false);
  readonly dodecatemoriaPoint = signal('tutti');
  readonly availableDodecatemoriaPoints = computed(()=>{
    const chart=this.chartResult();
    if(chart?.kind!=='ready') return [];
    const settings=this.chartSettings();
    return ['Sun','Moon','Mercury','Venus','Mars','Jupiter','Saturn'].filter(name=>
      chart.chart.bodies.some(body=>body.id===name) && settings.points[name as keyof typeof settings.points]?.shown);
  });
  private readonly resetUnavailableProjection = effect(()=>{
    const selected=this.dodecatemoriaPoint();
    if(selected!=='tutti' && !this.availableDodecatemoriaPoints().includes(selected)) this.dodecatemoriaPoint.set('tutti');
  });
  selectDodecatemoriaPoint(value:string):void {
    if(value==='tutti' || this.availableDodecatemoriaPoints().includes(value)) this.dodecatemoriaPoint.set(value);
  }
  readonly fixedStarsBusy=signal(false);
  readonly showFixedStarsOnWheel=signal(false);
  readonly selectedFixedStarId=signal<number|null>(null);
  readonly fixedStarSearch=signal('');
  readonly fixedStarMagnitudeLimit=signal<number|null>(null);
  readonly fixedStarsIncludeUnknownMagnitude=signal(true);
  readonly fixedStarLongitudeOrb=signal(1);
  readonly fixedStarAxisOrb=signal(1);
  readonly fixedStarsContactsOnly=signal(false);
  readonly fixedStarsIncludeDodecatemoria=signal(false);
  readonly fixedStarDefaultsStatus=signal<'saved'|'error'|null>(null);
  readonly starPreferencesReady=signal(false);
  async saveFixedStarDefaults():Promise<void> {
    const saved=await writeDeviceStars({magnitude:this.fixedStarMagnitudeLimit(),includeUnknown:this.fixedStarsIncludeUnknownMagnitude(),
      longitudeOrb:this.fixedStarLongitudeOrb(),axisOrb:this.fixedStarAxisOrb()});
    this.fixedStarDefaultsStatus.set(saved ? 'saved' : 'error');
  }
  private async loadFixedStarDefaults():Promise<void> {
    const value=await readDeviceStars();if(this.destroyed) return;
    this.fixedStarMagnitudeLimit.set(value.magnitude);this.fixedStarsIncludeUnknownMagnitude.set(value.includeUnknown);
    this.fixedStarLongitudeOrb.set(value.longitudeOrb);this.fixedStarAxisOrb.set(value.axisOrb);
    this.starPreferencesReady.set(true);
  }
  setFixedStarOrb(input:HTMLInputElement, kind:'longitude'|'axis'):void {
    const target=kind==='longitude' ? this.fixedStarLongitudeOrb : this.fixedStarAxisOrb;
    const value=input.valueAsNumber;
    if (Number.isFinite(value) && value>=0 && value<=15) target.set(value);
    else input.value=String(target());
  }
  setFixedStarMagnitude(input:HTMLInputElement):void {
    if(input.value==='' || input.valueAsNumber>20) {this.fixedStarMagnitudeLimit.set(null);return;}
    const value=input.valueAsNumber;
    if(Number.isFinite(value) && value>=-10 && value<=20) this.fixedStarMagnitudeLimit.set(value);
    else input.value=this.fixedStarMagnitudeLimit()?.toString() ?? '';
  }
  private readonly fixedStarsSnapshot=signal<{chart:ChartCalculationResult;utcIso:string;result:FixedStarsResult}|null>(null);
  readonly fixedStarsResult=computed(()=>{
    const saved=this.fixedStarsSnapshot();
    return saved && saved.chart===this.chartResult() && saved.utcIso===this.chartUtc() ? saved.result : null;
  });
  readonly fixedStarContacts=computed<Map<number,StarChartContact>>(()=>{
    const result=this.fixedStarsResult(),chart=this.chartResult(),houseId=this.selectedHouse();
    if(result?.kind!=='ready' || chart?.kind!=='ready') return new Map();
    const data=buildTemaRenderData(chart.chart,this.chartUtc());
    if(!data) return new Map();
    const visible=this.chartSettings().points;
    const points=visibleNatalLongitudes(data,visible);
    const projected=this.fixedStarsIncludeDodecatemoria()
      ? visibleDodecatemoriaLongitudes(data,visible,this.dodecatemoriaPoint()) : {};
    const house=houseId ? data.houses[houseId] ?? null : null;
    return new Map(result.stars.map(star=>[star.id,fixedStarChartContact(star,points,projected,house,
      this.fixedStarLongitudeOrb(),this.fixedStarAxisOrb())]));
  });
  readonly matchingFixedStars=computed(()=>{
    const result=this.fixedStarsResult(),query=this.fixedStarSearch().trim().toLocaleLowerCase();
    if(result?.kind!=='ready') return [];
    const contacts=this.fixedStarContacts(),onlyContacts=this.fixedStarsContactsOnly();
    return result.stars.filter(star=>{
      const contact=contacts.get(star.id);
      return starWithinMagnitude(star,this.fixedStarMagnitudeLimit(),this.fixedStarsIncludeUnknownMagnitude()) &&
        (!onlyContacts || (contact?.kind==='ready' && (contact.axis!==null || contact.conjunctions.length>0 || contact.projectedConjunctions.length>0))) &&
        (star.name.toLocaleLowerCase().includes(query) || star.constellation?.toLocaleLowerCase().includes(query));
    });
  });
  readonly displayedFixedStars=computed(()=>{
    const chart=this.chartResult(),house=this.selectedHouse();
    const cusps=chart?.kind==='ready' ? chart.chart.houses.find(item=>item.id===house)?.cuspsDeg : undefined;
    const contacts=this.fixedStarContacts();
    return this.matchingFixedStars().slice(0,100).map(star=>({...fixedStarDisplay(star,cusps),contact:contacts.get(star.id)}));
  });
  readonly selectedFixedStar=computed(()=>this.displayedFixedStars().find(row=>row.star.id===this.selectedFixedStarId()) ?? null);
  readonly selectedStarInterpretations=computed(()=>{
    const selected=this.selectedFixedStar(),contact=selected?.contact,values=selected?.star.interpretations;
    if(!contact || contact.kind!=='ready' || !values) return [];
    const names=[...contact.conjunctions,...(contact.axis ? [contact.axis] : [])].map(name=>({name,projected:false}));
    names.push(...contact.projectedConjunctions.map(name=>({name,projected:true})));
    return names.filter(item=>Object.hasOwn(values,item.name) && values[item.name]).map(item=>({...item,text:values[item.name]}));
  });
  readonly fixedStarsForWheel=computed(()=>this.showFixedStarsOnWheel() ? this.matchingFixedStars().slice(0,32)
    .map(star=>({id:star.id,longitude:star.longitudeDeg,magnitude:star.magnitude})) : []);
  async toggleStarsFromChart():Promise<void> {
    if(this.showFixedStarsOnWheel()) {this.showFixedStarsOnWheel.set(false);this.selectedFixedStarId.set(null);return;}
    if(this.fixedStarsResult()?.kind!=='ready') await this.loadFixedStars();
    if(this.fixedStarsResult()?.kind==='ready') this.showFixedStarsOnWheel.set(true);
  }
  async loadFixedStars():Promise<void> {
    this.pauseLiveSky();
    const chart=this.chartResult(),utcIso=this.chartUtc(),place=this.chartPlace,generation=this.startupGeneration;
    if(chart?.kind!=='ready' || !place || this.chartDataOutdated() || this.fixedStarsBusy() || this.previousNewMoonBusy() || this.ephemerisBusy()) return;
    this.fixedStarsBusy.set(true);
    try {
      const result=await fixedStars({utcIso,latMicro:Math.round(Number(place.latitude)*1e6),lngMicro:Math.round(Number(place.longitude)*1e6)});
      if(!this.destroyed && this.chartResult()===chart && this.chartUtc()===utcIso && this.chartPlace===place && this.startupGeneration===generation)
        this.fixedStarsSnapshot.set({chart,utcIso,result});
    } finally {this.fixedStarsBusy.set(false);}
  }
  readonly dodecatemoria = computed(()=>{
    const result=this.chartResult();
    if(result?.kind!=='ready') return [];
    const data=buildTemaRenderData(result.chart,this.chartUtc());
    return data ? dodecatemoriaRows(data,this.effectiveHouse()) : [];
  });
  readonly showChartLots=signal(false);
  private readonly synodSnapshot=signal<{chart:ChartCalculationResult;utcIso:string;overlay:OverlayChart|null;result:SynodResult}|null>(null);
  readonly synodResult=computed(()=>{
    const saved=this.synodSnapshot();
    return saved && saved.chart===this.chartResult() && saved.utcIso===this.chartUtc() && saved.overlay===this.overlay() && !this.chartDataOutdated() ? saved.result : null;
  });
  readonly synodRows=computed(()=>{const result=this.synodResult();return result?.kind==='ready' ? orderSynods(result.records) : [];});
  readonly synodInstants=synodInstants;
  synodTime(millis:number):string {return new Date(millis).toISOString().replace('T',' ').replace('.000Z',' UTC');}
  async loadSynods():Promise<void> {
    this.pauseLiveSky();
    const chart=this.chartResult(),utcIso=this.chartUtc(),overlay=this.overlay(),generation=this.startupGeneration;
    if(chart?.kind!=='ready' || this.chartDataOutdated() || this.ephemerisImportBlocked()) return;
    const instant=Date.parse(this.mode()==='transits' && overlay ? overlay.utcIso : utcIso);
    this.synodBusy.set(true);this.synodSnapshot.set(null);
    try {
      const result=await synodEvents(instant);
      if(!this.destroyed && generation===this.startupGeneration && chart===this.chartResult() && utcIso===this.chartUtc() && overlay===this.overlay() && !this.chartDataOutdated())
        this.synodSnapshot.set({chart,utcIso,overlay,result});
    } finally {this.synodBusy.set(false);}
  }
  async openSynod(record:SynodRecord,millis:number):Promise<void> {
    this.pauseLiveSky();
    const chart=this.chartResult(),place=this.chartPlace,utcIso=this.chartUtc(),comparison=this.overlay(),generation=this.startupGeneration,mode=this.mode(),panel=this.chartPanel();
    if(chart?.kind!=='ready' || !place || this.chartDataOutdated() || this.ephemerisImportBlocked() ||
      !this.synodRows().includes(record) || !synodInstants(record).some(item=>item.millis===millis)) return;
    this.overlayBusy.set(true);this.overlayError.set(false);
    try {
      const target=new Date(millis).toISOString();
      const result=await calculateChart({utcIso:target,latMicro:Math.round(Number(place.latitude)*1e6),lngMicro:Math.round(Number(place.longitude)*1e6)});
      if(this.destroyed || generation!==this.startupGeneration || chart!==this.chartResult() || utcIso!==this.chartUtc() || comparison!==this.overlay() || place!==this.chartPlace || this.tab()!=='chart' || mode!==this.mode() || panel!==this.chartPanel()) return;
      if(result.kind!=='ready') {this.overlayError.set(true);return;}
      this.overlay.set({chart:result.chart,provider:result.provider,utcIso:target,name:record.body+' · '+this.synodTime(millis),sessionId:null});
      this.archivedOverlayId.set('');this.mode.set('transits');this.chartPanel.set('chart');
    } finally {this.overlayBusy.set(false);}
  }
  readonly showWheelKleroi=signal(false);
  readonly wheelKleroiFilter=signal<KleroiFilter>('all');
  setWheelKleroiFilter(value:string):void {
    if(value==='all' || value==='principal' || value==='planetary') this.wheelKleroiFilter.set(value);
  }
  readonly wheelKleroi=computed(()=>{
    const result=this.chartResult();
    if(!this.showWheelKleroi() || this.mode()!=='natal' || this.chartDataOutdated() || result?.kind!=='ready') return [];
    const lots=chartLots(buildTemaRenderData(result.chart,this.chartUtc()),this.selectedHouse(),true);
    return filterWheelKleroi(lots?.kleroi ?? [],this.wheelKleroiFilter());
  });
  private readonly previousNewMoonSnapshot=signal<{chart:ChartCalculationResult;utcIso:string;result:PreviousNewMoon}|null>(null);
  readonly previousNewMoonResult=computed(()=>{
    const saved=this.previousNewMoonSnapshot();
    return saved && saved.chart===this.chartResult() && saved.utcIso===this.chartUtc() && !this.chartDataOutdated() ? saved.result : null;
  });
  async loadPreviousNewMoon():Promise<void> {
    this.pauseLiveSky();
    const chart=this.chartResult(),utcIso=this.chartUtc(),generation=this.startupGeneration;
    if(chart?.kind!=='ready' || this.chartDataOutdated() || this.ephemerisImportBlocked()) return;
    this.previousNewMoonSnapshot.set(null);this.previousNewMoonBusy.set(true);
    try {
      const result=await previousNewMoon(chart.chart.julianDayUt);
      if(!this.destroyed && this.chartResult()===chart && this.chartUtc()===utcIso &&
          this.startupGeneration===generation && !this.chartDataOutdated())
        this.previousNewMoonSnapshot.set({chart,utcIso,result});
    } finally {this.previousNewMoonBusy.set(false);}
  }
  readonly arabicPartsGroup=signal('essentials');
  readonly arabicWheelRequest=signal<{chart:ChartCalculationResult;group:string;name:string;formula:string}|null>(null);
  private readonly clearArabicWheelOnChartChange=effect(()=>{
    const request=this.arabicWheelRequest(),chart=this.chartResult();
    if(request && request.chart!==chart) this.arabicWheelRequest.set(null);
  });
  selectArabicWheel(part:ArabicPartRow):void {
    const chart=this.chartResult();
    if(chart?.kind!=='ready' || this.chartDataOutdated() || this.mode()==='synastry' || this.mode()==='latitude' || !this.arabicPartsRows().includes(part)) return;
    this.arabicWheelRequest.set({chart,group:this.arabicPartsGroup(),name:part.name,formula:part.formula ?? ''});
    this.chartPanel.set('chart');
  }
  readonly arabicHouseGroups=Array.from({length:12},(_,index)=>index+1);
  setArabicPartsGroup(value:string):void {
    if(value==='essentials' || /^(?:[1-9]|1[0-2])$/.test(value)) this.arabicPartsGroup.set(value);
  }
  private readonly chartLotsData=computed(()=>{
    const result=this.chartResult();
    if((!this.showChartLots() && !this.arabicWheelRequest()) || this.chartDataOutdated() || result?.kind!=='ready') return null;
    const moon=this.previousNewMoonResult();
    return chartLots(buildTemaRenderData(result.chart,this.chartUtc()),this.selectedHouse(),true,
      moon?.kind==='ready' ? moon.longitudeDeg : undefined);
  });
  readonly chartLotsResult=computed(()=>this.showChartLots()?this.chartLotsData():null);
  readonly arabicWheelSelection=computed<ArabicWheelSelection|null>(()=>{
    const request=this.arabicWheelRequest(),result=this.chartResult(),houseId=this.selectedHouse();
    if(!request || request.chart!==result || result?.kind!=='ready' || !houseId || this.chartDataOutdated() || (this.mode()!=='natal' && this.mode()!=='transits')) return null;
    const lots=this.chartLotsData(),parts=lots?.parts;
    if(!lots || !parts) return null;
    const rows=request.group==='essentials'?parts.essentials:parts.houses[Number(request.group)-1] ?? [];
    const part=rows.find(row=>row.name===request.name && (row.formula ?? '')===request.formula);
    const data=buildTemaRenderData(result.chart,this.chartUtc()),house=data?.houses[houseId];
    if(!part || !data || !house) return null;
    const selection={part,kleroi:lots.kleroi};
    return applyArabicWheel({planets:{...data.planets},partiArabe:{}},{mostraPartiArabe:false,partiArabe:{}},house,selection) ? selection : null;
  });
  readonly arabicPartsRows=computed(()=>{
    const parts=this.chartLotsResult()?.parts,group=this.arabicPartsGroup();
    if(!parts) return [];
    return group==='essentials' ? parts.essentials : parts.houses[Number(group)-1] ?? [];
  });
  readonly calculating = signal(false);
  readonly overlayBusy = signal(false);
  readonly overlayError = signal(false);
  readonly mode = signal<ChartMode>('natal');
  readonly overlay = signal<(OverlayChart & {name: string; sessionId: number | null}) | null>(null);
  readonly effectiveMode = computed(() => (this.mode() === 'transits' || this.mode() === 'synastry') && !this.overlay() ? 'natal' : this.mode());
  readonly synastryDirection = signal<'A_TO_B'|'B_TO_A'>('A_TO_B');
  readonly chartSettings = signal<ChartSettings>(defaultChartSettings());
  readonly natalAspectRows = computed(() => {
    const result = this.chartResult();
    if (result?.kind !== 'ready') return [];
    const natal = buildTemaRenderData(result.chart, this.chartUtc());
    if (!natal) return [];
    return aspectTable(natal, null, this.chartSettings(), ASPECT_DEFINITIONS, 'A_TO_B', {provider:result.provider,chart:result.chart,utcIso:this.chartUtc()});
  });
  readonly comparisonAspectRows = computed(() => {
    const result = this.chartResult();
    if (result?.kind !== 'ready') return [];
    const natal = buildTemaRenderData(result.chart, this.chartUtc());
    if (!natal) return [];
    const comparison = this.overlay();
    const mode = this.effectiveMode();
    if (!comparison || (mode !== 'transits' && mode !== 'synastry')) return [];
    const other = buildTemaRenderData(comparison.chart, comparison.utcIso);
    if (!other) return [];
    return mode === 'transits'
      ? aspectTable(other, natal, this.chartSettings(), ASPECT_DEFINITIONS, 'SKY_TO_NATAL', {provider:comparison.provider,chart:comparison.chart,utcIso:comparison.utcIso}, {provider:result.provider,chart:result.chart,utcIso:this.chartUtc()})
      : this.synastryDirection()==='A_TO_B'
        ? aspectTable(natal,other,this.chartSettings(),ASPECT_DEFINITIONS,'A_TO_B')
        : aspectTable(other,natal,this.chartSettings(),ASPECT_DEFINITIONS,'B_TO_A');
  });
  readonly synastryHouseRows = computed(()=>{
    const result=this.chartResult(),comparison=this.overlay(),house=this.effectiveHouse();
    if(result?.kind!=='ready' || this.effectiveMode()!=='synastry' || !comparison || !house) return [];
    const natal=buildTemaRenderData(result.chart,this.chartUtc()),other=buildTemaRenderData(comparison.chart,comparison.utcIso);
    if(!natal || !other) return [];
    return this.synastryDirection()==='A_TO_B'
      ? synastryHouseRows(natal,other,house,this.chartSettings().points)
      : synastryHouseRows(other,natal,house,this.chartSettings().points);
  });
  readonly navigationError = signal(false);
  readonly navigationCalculationError = signal(false);
  readonly liveSky = signal(false);
  readonly liveSkyBusy = signal(false);
  readonly skyReturnError = signal(false);
  private skyPlace:ChartPlace={zone:'Europe/Rome',latitude:'41.893',longitude:'12.483',label:'Roma'};
  private liveSkyTimer: ReturnType<typeof setInterval> | undefined;
  private liveSkyGeneration = 0;
  private destroyed = false;
  private readonly onVisibilityChange = (): void => {
    if (document.hidden) {this.clearAccountSyncTimer();this.pauseLiveSky();this.stopSkyHold();this.suspendAccountForm();this.accountSavedForm.set(null);this.pendingDiscardForm.set(false);this.pendingKeepDelete.set(null);this.accountCreateIssues.set([]);this.accountCharts.set([]);this.accountSynced.set(false);this.accountConflictReview.set(null);this.pendingAcceptRemote.set(null);this.pendingConflictMerge.set(null);this.pendingKeepMissing.set(null);this.pendingAccountAmbiguity.set(null);this.accountImportNotice.set('');this.accountImportIssues.set([]);this.clearOwnedArchiveView();this.clearAccountView();}
    else {if(this.accountState()==='pending' || this.accountState()==='connected' || this.accountState()==='resume_available') void this.accountAction('status');void this.refreshMoment();}
  };
  readonly pendingSkyStep = signal<PendingSkyStep | null>(null);
  private readonly navigationBase = signal<NavigationBase | null>(null);
  private readonly transitBase = signal<(OverlayChart & {name:string;sessionId:number|null}) | null>(null);
  readonly canRestoreNavigation = computed(() => {
    if(this.mode()==='transits') {const initial=this.transitBase(),current=this.overlay();return !!initial && !!current && initial.utcIso!==current.utcIso;}
    const base = this.navigationBase();
    const place = this.chartPlace;
    return !!base && !!place && this.chartResult()?.kind === 'ready' && (this.chartUtc() !== base.utcIso ||
      place.zone !== base.place.zone || Number(place.latitude) !== Number(base.place.latitude) || Number(place.longitude) !== Number(base.place.longitude));
  });
  skyStep: SkyStep = 'minute';
  skyAmount = 4;
  private holdTimer:ReturnType<typeof setTimeout>|undefined;
  private holdGeneration=0;
  readonly sessionCharts = signal<readonly SessionChart[]>([]);
  readonly pendingSessionDelete = signal<number|null>(null);
  sessionName = '';
  private nextSessionId = 1;
  private chartPlace: ChartPlace | null = null;
  private chosenPlace: Place | null = null;
  private newChartBackup:FormBackup|null=null;
  readonly newChartError=signal('');
  relocationLatitude = '';
  relocationLongitude = '';
  relocationZone = '';
  relocationMode: RelocationMode = 'instant';
  relocationOccurrence: '' | 'earlier' | 'later' = '';
  readonly relocationError = signal<Exclude<RelocationResult['kind'], 'ready'> | ''>('');
  readonly relocationQuery = signal('');
  readonly relocationResults = signal<readonly Place[]>([]);
  readonly relocationSearchState = signal<'idle' | 'loading' | 'ready' | 'error'>('idle');
  private relocationTicket = 0;
  private relocationTimer: ReturnType<typeof setTimeout> | undefined;
  private relocationLabel = '';
  utc = '2000-01-01T12:00';
  timezone = 'UTC';
  occurrence: '' | 'earlier' | 'later' = '';
  readonly timeError = signal('');
  latitude = '';
  longitude = '';

  searchPlace(value: string): void {
    this.pendingSkyStep.set(null);
    this.placeQuery.set(value);
    this.placeResults.set([]);
    this.placeError.set(false);
    this.placeState.set('idle');
    const ticket = ++this.placeTicket;
    clearTimeout(this.placeTimer);
    if (value.trim().length < 2 || value.trim().length > 80) return;
    this.placeState.set('loading');
    this.placeTimer = setTimeout(async () => {
      try {
        const results = await searchPlaceCatalog(value, this.locale());
        if (ticket === this.placeTicket) { this.placeResults.set(results); this.placeState.set('ready'); }
      } catch { if (ticket === this.placeTicket) { this.placeError.set(true); this.placeState.set('idle'); } }
    }, 200);
  }

  choosePlace(place: Place): void {
    this.pauseLiveSky();
    if (this.calculating() || this.overlayBusy()) return;
    ++this.placeTicket;
    clearTimeout(this.placeTimer);
    this.latitude = String(place.latitude);
    this.chosenPlace = place;
    this.longitude = String(place.longitude);
    this.timezone = place.zone;
    this.occurrence = '';
    this.placeQuery.set(placeLabel(place));
    this.placeResults.set([]);
    this.placeState.set('idle');
    this.timeError.set('');
    this.pendingSkyStep.set(null);
    if(this.tab()==='new-chart') {this.queueAccountForm();return;}
    this.closeRelocation();
    this.navigationBase.set(null);
    this.navigationCalculationError.set(false);
    this.chartResult.set(null);
    this.chartPlace = null;
    this.overlay.set(null);
    this.mode.set('natal');
    this.selectedPlanet.set(null);
  }
  selectPlanet(id: string): void {
    const result = this.chartResult();
    if (result?.kind !== 'ready') return;
    this.selectedPlanet.set(nextPlanetSelection(result.chart.bodies, this.selectedPlanet(), id));
  }
  openNewChart(copyCurrent=false,invalidTime=false):void {
    if(copyCurrent && this.accountViewActive && this.accountViewSource) {void this.beginAccountFormCopy(this.accountViewSource,invalidTime);return;}
    this.showNewChart(copyCurrent);
  }
  private showNewChart(copyCurrent=false):void {
    if(this.calculating() || this.overlayBusy() || this.archiveBusy()) return;
    this.selectedMomentId=null;
    if(this.chartIsSky() && this.chartPlace) this.skyPlace={...this.chartPlace};
    this.pauseLiveSky();++this.startupGeneration;
    this.newChartBackup={name:this.chartInputName,utc:this.utc,timezone:this.timezone,occurrence:this.occurrence,
      latitude:this.latitude,longitude:this.longitude,query:this.placeQuery(),place:this.chosenPlace};
    if(!copyCurrent) {
      this.chartInputName='';this.chosenPlace=null;this.placeQuery.set('');this.latitude='';this.longitude='';
      let zone='UTC';try {zone=Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';} catch { /* UTC fallback */ }
      const local=instantToCivilExact(Date.now(),zone);
      this.timezone=local ? zone : 'UTC';this.utc=local?.civil ?? instantToCivilExact(Date.now(),'UTC')!.civil;this.occurrence=local?.occurrence ?? '';
    }
    this.placeResults.set([]);this.placeState.set('idle');this.placeError.set(false);this.timeError.set('');this.newChartError.set('');
    this.archiveNotice.set('');this.tab.set('new-chart');
  }
  private async finishAccountForm():Promise<boolean> {
    const queue=this.formDraftQueue;
    if(!queue) return true;
    this.queueAccountForm();this.accountBusy.set(true);
    try {
      const saved=await queue.flush();
      if(!saved || this.formDraftQueue!==queue) {this.accountFormStatus.set('blocked');return false;}
      queue.close();this.formDraftQueue=null;this.formDraftSource=null;this.accountFormStatus.set('idle');
      if(!document.hidden && this.accountState()==='connected') void this.refreshAccountForm(this.accountEpoch);
      return true;
    } finally {this.accountBusy.set(false);}
  }
  private async flushAccountForm():Promise<boolean> {
    const queue=this.formDraftQueue;
    if(!queue) return true;
    this.queueAccountForm();const saved=await queue.flush();
    if(!saved || this.formDraftQueue!==queue) {this.accountFormStatus.set('blocked');return false;}
    return true;
  }
  private closeSavedAccountForm():void {
    if(!this.formDraftQueue) return;
    this.formDraftQueue.close();this.formDraftQueue=null;this.formDraftSource=null;this.accountFormStatus.set('idle');
    if(!document.hidden && this.accountState()==='connected') void this.refreshAccountForm(this.accountEpoch);
  }
  async cancelNewChart():Promise<boolean> {
    if(this.calculating() || this.archiveBusy()) return false;
    if(!await this.finishAccountForm()) return false;
    const old=this.newChartBackup;
    if(old) {this.chartInputName=old.name;this.utc=old.utc;this.timezone=old.timezone;this.occurrence=old.occurrence;
      this.latitude=old.latitude;this.longitude=old.longitude;this.placeQuery.set(old.query);this.chosenPlace=old.place;}
    this.newChartBackup=null;this.selectedMomentId=null;this.newChartError.set('');this.timeError.set('');
    this.tab.set(this.chartResult()?.kind==='ready'?'chart':'archive');
    return true;
  }
  async calculate(navigating = false, destination?: ChartPlace): Promise<void> {
    if(this.ephemerisBusy()) return;
    const fromNewChart=this.tab()==='new-chart';
    const formSourceAtStart=fromNewChart ? this.formDraftSource : null,privacyEpochAtStart=this.archivePrivacyEpoch;
    const formStillCurrent=()=>!formSourceAtStart || (!this.destroyed && !document.hidden && this.formDraftSource===formSourceAtStart && this.archivePrivacyEpoch===privacyEpochAtStart);
    const accountViewAtStart=this.accountViewActive, accountEpochAtStart=this.accountEpoch;
    if(fromNewChart && !this.runtime()) return;
    if (!navigating) {this.pauseLiveSky();++this.startupGeneration;}
    if (this.calculating() || this.overlayBusy() || (!navigating && this.archiveBusy())) return;
    this.pendingArchiveUpdate.set(false);
    if(!navigating) {this.archiveNotice.set('');this.electiveOpen.set(false);}
    if (!navigating && !fromNewChart) this.activeArchiveId.set(null);
    if(fromNewChart) this.newChartError.set('');
    const lat = Number(this.latitude), lng = Number(this.longitude);
    if (!this.latitude.trim() || !this.longitude.trim() || !Number.isFinite(lat) || !Number.isFinite(lng) || Math.abs(lat) > 90 || Math.abs(lng) > 180) {
      if(fromNewChart) this.newChartError.set('invalid_request');
      else {if (!navigating) this.navigationBase.set(null);this.chartResult.set({kind:'invalid_request'});}
      return;
    }
    const resolved = civilTimeToUtc(this.utc, this.timezone.trim(), this.occurrence);
    if (resolved.kind !== 'ready') { if (!navigating && !fromNewChart) this.navigationBase.set(null); this.timeError.set(resolved.kind); if(!fromNewChart) this.chartResult.set(null); return; }
    const previous = navigating ? this.chartResult() : null;
    const previousPlace = navigating ? this.chartPlace : null;
    const previousUtc = this.chartUtc();
    this.timeError.set('');
    this.navigationError.set(false);
    this.navigationCalculationError.set(false);
    this.pendingSkyStep.set(null);
    this.calculating.set(true);
    if (!navigating && !fromNewChart) this.chartResult.set(null);
    try {
      const utcIso = resolved.utcIso;
      let savedId:string|null=null;
      let savedBaseline:ChartRecordV1|null=null;
      if (fromNewChart && this.runtime() !== 'ios') {
        if(!await this.flushAccountForm() || !formStillCurrent()) return;
        const place=this.chosenPlace;
        const label=place && place.latitude===lat && place.longitude===lng && (!place.zone || place.zone===this.timezone.trim()) && this.placeQuery()===placeLabel(place) ? this.placeQuery() : '';
        const data={name:Array.from(this.chartInputName.trim()).slice(0,80).join(''),utcIso,timeZone:this.timezone.trim(),
          latMicro:Math.round(lat*1e6),lngMicro:Math.round(lng*1e6),placeName:label};
        const signature=JSON.stringify(data);
        let id:string|null=null;
        try {id=this.lastFailedAutosave?.signature===signature ? this.lastFailedAutosave.id : newChartId();} catch {this.archiveState.set({kind:'unavailable'});}
        if (id) {
          this.lastFailedAutosave={signature,id};
          this.archiveBusy.set(true);this.archiveNotice.set('');
          try {
            const response=await this.privateArchiveOperation({operation:'save',chart:{id,...data}});
            if(!formStillCurrent()) return;
            this.archiveState.set(response);
            if(response.kind==='ready') {
              savedId=id;savedBaseline={id,...data};this.lastFailedAutosave={signature,id};this.archiveNotice.set('saved');
              this.accountViewActive=false;
              const momentId=this.selectedMomentId;this.selectedMomentId=null;
              if(momentId) {
                const acknowledged=await acknowledgeMoment(momentId);this.momentAckError.set(!acknowledged);
                if(acknowledged && this.pendingMoment()?.id===momentId) {this.pendingMoment.set(null);void this.refreshMoment();}
              }
            }
            else return;
          } finally {this.archiveBusy.set(false);}
        } else return;
      }
      const result = await calculateChart({utcIso, latMicro: Math.round(lat * 1e6), lngMicro: Math.round(lng * 1e6)});
      if(!formStillCurrent()) return;
      if(accountViewAtStart && !fromNewChart && (!this.accountViewActive || document.hidden || this.accountEpoch!==accountEpochAtStart)) return;
      if(fromNewChart && result.kind!=='ready') {this.newChartError.set(result.kind);return;}
      if (navigating && result.kind !== 'ready' && previous?.kind === 'ready' && previousPlace) {
        const local = instantToCivilExact(Date.parse(previousUtc), previousPlace.zone);
        if (local) this.setSkyTime(local, previousPlace);
        this.chartResult.set(previous);
        this.navigationCalculationError.set(true);
        return;
      }
      this.closeRelocation();
      this.overlay.set(null);
      this.overlayError.set(false);
      this.mode.set('natal');
      this.chartUtc.set(utcIso);
      this.selectedPlanet.set(null);
      const previousHouse = this.preferredHouse() ?? this.selectedHouse() ?? 'placido';
      this.selectedHouse.set(result.kind === 'ready' ? result.chart.houses.find(h => h.id === previousHouse)?.id ?? result.chart.houses[0]?.id ?? null : null);
      const place = this.chosenPlace;
      const label = destination ? destination.label : navigating && previousPlace ? previousPlace.label : place && place.latitude === lat && place.longitude === lng && (!place.zone || place.zone === this.timezone.trim()) && this.placeQuery() === placeLabel(place) ? this.placeQuery() : '';
      this.chartPlace = result.kind === 'ready' ? {zone: this.timezone.trim(), latitude: this.latitude, longitude: this.longitude, label} : null;
      if(navigating && result.kind==='ready' && this.chartIsSky() && this.chartPlace) this.skyPlace={...this.chartPlace};
      if (!navigating && result.kind==='ready') {this.activeArchiveId.set(savedId);this.activeArchiveBaseline=savedBaseline;this.sessionName=this.chartInputName.trim();this.lastFailedAutosave=null;}
      if (!navigating) this.navigationBase.set(result.kind === 'ready' && this.chartPlace ? {utcIso, place:{...this.chartPlace}, result} : null);
      this.chartResult.set(result);
      if (!navigating && result.kind === 'ready') {this.chartName.set(this.chartInputName.trim());this.chartIsSky.set(false);this.chartPanel.set('chart');if(fromNewChart) {this.closeSavedAccountForm();this.newChartBackup=null;this.tab.set('chart');}}
    } finally { this.calculating.set(false); }
  }
  setNow(): void {
    this.pauseLiveSky();
    this.pendingSkyStep.set(null);
    const local = instantToCivil(Date.now(), this.timezone.trim());
    if (!local) { this.timeError.set('unknown_zone'); return; }
    this.utc = local.civil;
    this.occurrence = local.occurrence;
    this.timeError.set('');
    this.queueAccountForm();
  }
  async navigateToNow(): Promise<void> {
    this.pauseLiveSky();
    const place = this.chartPlace;
    if (this.calculating() || this.overlayBusy() || !place || this.chartResult()?.kind !== 'ready') return;
    const local = instantToCivilExact(Math.floor(Date.now() / 1000) * 1000, place.zone);
    if (!local) { this.navigationCalculationError.set(true); return; }
    await this.applySkyTime(local);
  }
  async navigateSky(direction: -1 | 1, unit:SkyStep=this.skyStep, requestedAmount:number=Number(this.skyAmount)): Promise<void> {
    this.pauseLiveSky();
    const place = this.chartPlace;
    if (this.calculating() || this.overlayBusy() || !place || this.chartResult()?.kind !== 'ready') return;
    this.pendingSkyStep.set(null);
    this.navigationCalculationError.set(false);
    const amount = requestedAmount;
    if (!Number.isInteger(amount) || amount < 1 || amount > 30) { this.navigationError.set(true); return; }
    const baseUtc=this.navigationUtc();
    const next = skyStepTarget(baseUtc, place.zone, unit, amount * direction);
    if (next.kind === 'invalid') { this.navigationError.set(true); return; }
    this.navigationError.set(false);
    if (next.kind !== 'ready') {
      this.pendingSkyStep.set({kind:next.kind, civil:next.civil, baseUtc, zone:place.zone});
      return;
    }
    await this.applySkyTime(next.value);
  }
  stopSkyHold():void {++this.holdGeneration;if(this.holdTimer!==undefined) clearTimeout(this.holdTimer);this.holdTimer=undefined;}
  holdSky(event:PointerEvent,direction:-1|1,unit:SkyStep=this.skyStep,amount:number=Number(this.skyAmount)):void {
    if(event.button!==0 || this.calculating() || this.overlayBusy()) return;
    this.stopSkyHold();
    try {(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);} catch { /* Capture is best effort. */ }
    const generation=this.holdGeneration;
    const move=async (delay:number):Promise<void>=>{
      if(generation!==this.holdGeneration || this.destroyed || this.tab()!=='chart') return;
      await this.navigateSky(direction,unit,amount);
      if(generation!==this.holdGeneration || this.destroyed || this.pendingSkyStep() || this.navigationError() || this.navigationCalculationError()) return;
      this.holdTimer=setTimeout(()=>{this.holdTimer=undefined;void move(90);},delay);
    };
    void move(350);
  }
  clickSky(event:MouseEvent,direction:-1|1,unit:SkyStep=this.skyStep,amount:number=Number(this.skyAmount)):void {
    if(event.detail===0) void this.navigateSky(direction,unit,amount);
  }
  private setSkyTime(value: CivilTime, place: ChartPlace): void {
    this.timezone = place.zone;
    this.latitude = place.latitude;
    this.longitude = place.longitude;
    this.placeQuery.set(place.label);
    this.utc = value.civil;
    this.occurrence = value.occurrence;
  }
  private async applySkyTime(value: CivilTime): Promise<void> {
    const place = this.chartPlace;
    if (!place || this.calculating() || this.overlayBusy() || this.chartResult()?.kind !== 'ready') return;
    if(this.mode()==='transits') {
      const current=this.overlay(),active=this.chartResult(),generation=this.startupGeneration;
      if(!current) return;
      const resolved=civilTimeToUtc(value.civil,place.zone,value.occurrence);
      if(resolved.kind!=='ready') {this.navigationCalculationError.set(true);return;}
      this.overlayBusy.set(true);this.navigationCalculationError.set(false);this.pendingSkyStep.set(null);
      try {
        const result=await calculateChart({utcIso:resolved.utcIso,latMicro:Math.round(Number(place.latitude)*1e6),lngMicro:Math.round(Number(place.longitude)*1e6)});
        if(this.destroyed || generation!==this.startupGeneration || this.chartResult()!==active || this.overlay()!==current || this.mode()!=='transits' || this.tab()!=='chart') return;
        if(result.kind!=='ready') {this.navigationCalculationError.set(true);return;}
        this.overlay.set({...current,chart:result.chart,provider:result.provider,utcIso:resolved.utcIso,sessionId:null});
      } finally {this.overlayBusy.set(false);}
      return;
    }
    this.setSkyTime(value, place);
    await this.calculate(true);
  }
  openRelocation(event: Event): void {
    this.pauseLiveSky();
    const place = this.chartPlace;
    const details = (event.currentTarget as HTMLElement | null)?.parentElement;
    if (!(details instanceof HTMLDetailsElement) || details.open || !place) return;
    ++this.relocationTicket;
    clearTimeout(this.relocationTimer);
    this.relocationLatitude = place.latitude;
    this.relocationLongitude = place.longitude;
    this.relocationZone = place.zone;
    this.relocationLabel = place.label;
    this.relocationQuery.set(place.label);
    this.relocationResults.set([]);
    this.relocationSearchState.set('idle');
    this.relocationError.set('');
    this.relocationMode = 'instant';
    this.relocationOccurrence = '';
  }
  private closeRelocation(): void {
    ++this.relocationTicket;
    clearTimeout(this.relocationTimer);
    this.relocationResults.set([]);
    this.relocationSearchState.set('idle');
    this.relocationError.set('');
    const panel = this.relocationPanel?.nativeElement;
    if (panel) panel.open = false;
  }
  searchRelocation(value: string): void {
    this.relocationQuery.set(value);
    this.relocationLabel = '';
    this.relocationResults.set([]);
    this.relocationSearchState.set('idle');
    const ticket = ++this.relocationTicket;
    clearTimeout(this.relocationTimer);
    if (value.trim().length < 2 || value.trim().length > 80) return;
    this.relocationSearchState.set('loading');
    this.relocationTimer = setTimeout(async () => {
      try {
        const results = await searchPlaceCatalog(value, this.locale());
        if (ticket === this.relocationTicket) { this.relocationResults.set(results); this.relocationSearchState.set('ready'); }
      } catch { if (ticket === this.relocationTicket) this.relocationSearchState.set('error'); }
    }, 200);
  }
  chooseRelocation(place: Place): void {
    if (this.calculating() || this.overlayBusy()) return;
    ++this.relocationTicket;
    clearTimeout(this.relocationTimer);
    this.relocationLatitude = String(place.latitude);
    this.relocationLongitude = String(place.longitude);
    this.relocationZone = place.zone;
    this.relocationLabel = placeLabel(place);
    this.relocationQuery.set(this.relocationLabel);
    this.relocationResults.set([]);
    this.relocationSearchState.set('idle');
    this.relocationError.set('');
  }
  editRelocation(): void { this.relocationLabel = ''; this.relocationError.set(''); this.relocationOccurrence = ''; }
  async relocateChart(): Promise<void> {
    this.pauseLiveSky();
    const place = this.chartPlace;
    if (this.calculating() || this.overlayBusy() || !place || this.chartResult()?.kind !== 'ready') return;
    const plan = planRelocation(this.chartUtc(), place.zone, this.relocationLatitude, this.relocationLongitude,
      this.relocationZone, this.relocationMode, this.relocationOccurrence);
    if (plan.kind !== 'ready') { this.relocationError.set(plan.kind); return; }
    this.relocationError.set('');
    const destination: ChartPlace = {zone:plan.zone, latitude:plan.latitude, longitude:plan.longitude, label:this.relocationLabel};
    this.setSkyTime(plan.local, destination);
    await this.calculate(true, destination);
  }
  restoreNavigation(): void {
    this.pauseLiveSky();
    if(this.mode()==='transits') {
      const initial=this.transitBase();
      if(!this.ephemerisBusy() && !this.overlayBusy() && initial && this.canRestoreNavigation()) {
        this.overlay.set(initial);this.pendingSkyStep.set(null);this.navigationError.set(false);this.navigationCalculationError.set(false);
      }
      return;
    }
    const base = this.navigationBase();
    if (this.ephemerisBusy() || !base || !this.canRestoreNavigation() || this.calculating() || this.overlayBusy()) return;
    const local = instantToCivilExact(Date.parse(base.utcIso), base.place.zone);
    if (!local) return;
    this.closeRelocation();
    this.setSkyTime(local, base.place);
    this.chartPlace = {...base.place};
    this.chartUtc.set(base.utcIso);
    this.chartResult.set(base.result);
    this.selectedHouse.update(house => base.result.chart.houses.find(item => item.id === house)?.id ?? base.result.chart.houses[0]?.id ?? null);
    this.selectedPlanet.set(null);
    this.pendingSkyStep.set(null);
    this.navigationError.set(false);
    this.navigationCalculationError.set(false);
    this.timeError.set('');
    this.overlay.set(null);
    this.overlayError.set(false);
    this.mode.set('natal');
  }
  async resolveSkyStep(occurrence: 'earlier' | 'later'): Promise<void> {
    const pending = this.pendingSkyStep();
    if (!pending || pending.kind !== 'ambiguous' || pending.baseUtc !== this.navigationUtc() || pending.zone !== this.chartPlace?.zone) return;
    await this.applySkyTime({civil:pending.civil, occurrence});
  }
  editNonexistentSkyStep(): void {
    const pending = this.pendingSkyStep(), place = this.chartPlace;
    if (!pending || pending.kind !== 'nonexistent' || !place || pending.baseUtc !== this.chartUtc() || pending.zone !== place.zone || this.calculating() || this.overlayBusy()) return;
    this.setSkyTime({civil:pending.civil, occurrence:''}, place);
    this.pendingSkyStep.set(null);
    this.openNewChart(true,true);
    this.timeError.set('nonexistent');
    setTimeout(()=>document.getElementById('chart-civil-time')?.focus());
  }
  saveSessionChart(): void {
    this.pauseLiveSky();
    const result = this.chartResult();
    if (this.runtime() !== 'ios' || this.sessionCharts().length >= 20 || this.calculating() || this.overlayBusy() || this.ephemerisBusy() || result?.kind !== 'ready' || !this.chartPlace) return;
    const id = this.nextSessionId++;
    const name = this.sessionName.trim().slice(0, 80) || `${this.locale() === 'it' ? 'Tema' : 'Chart'} ${id}`;
    this.sessionCharts.update(charts => [...charts, {id, name, utcIso: this.chartUtc(), place: {...this.chartPlace!}, result, house: this.selectedHouse()}]);
    this.sessionName = '';
  }
  sessionChartOutdated(chart:SessionChart):boolean {this.outdatedRevision();return this.outdatedCharts.has(chart.result);}
  restoreSessionChart(chart: SessionChart, stayOnHome = false): void {
    this.pauseLiveSky();
    if (this.ephemerisBusy() || this.calculating() || this.overlayBusy()) return;
    const local = instantToCivilExact(Date.parse(chart.utcIso), chart.place.zone);
    if (!local) return;
    this.accountViewActive=false;this.activeOwnedChart=false;
    if(this.chartIsSky() && this.chartPlace) this.skyPlace={...this.chartPlace};
    this.pendingArchiveUpdate.set(false);this.electiveOpen.set(false);this.chartInputName=chart.name;
    this.chartName.set(chart.name);this.chartIsSky.set(false);
    this.activeArchiveId.set(null);
    this.closeRelocation();
    ++this.placeTicket;
    clearTimeout(this.placeTimer);
    this.placeState.set('idle');
    this.placeError.set(false);
    this.chosenPlace = null;
    this.chartPlace = {...chart.place};
    this.timezone = chart.place.zone;
    this.latitude = chart.place.latitude;
    this.longitude = chart.place.longitude;
    this.placeQuery.set(chart.place.label);
    this.placeResults.set([]);
    this.utc = local.civil;
    this.occurrence = local.occurrence;
    this.chartUtc.set(chart.utcIso);
    this.selectedHouse.set(chart.result.chart.houses.find(h=>h.id===(chart.house ?? this.preferredHouse() ?? 'placido'))?.id ?? chart.result.chart.houses[0]?.id ?? null);
    this.selectedPlanet.set(null);
    this.timeError.set('');
    this.navigationError.set(false);
    this.pendingSkyStep.set(null);
    this.chartResult.set(chart.result);
    this.navigationBase.set({utcIso:chart.utcIso, place:{...chart.place}, result:chart.result});
    this.navigationCalculationError.set(false);
    this.overlay.set(null);
    this.mode.set('natal');
    if (!stayOnHome) {this.chartPanel.set('chart');this.tab.set('chart');}
  }
  removeSessionChart(id: number): void {
    this.sessionCharts.update(charts => charts.filter(chart => chart.id !== id));
    this.pendingSessionDelete.set(null);
    if (this.overlay()?.sessionId === id) this.overlay.set(null);
  }
  setChartSettings(settings: ChartSettings): void {
    if(!this.preferencesReady()) return;
    const next = sanitizeChartSettings(settings);
    this.chartSettings.set(next);
    this.persistChartPreferences();
  }
  setHousePreference(house:HouseSystemId):void {
    if(!this.preferencesReady()) return;
    this.preferredHouse.set(house);
    const result=this.chartResult();
    if(result?.kind==='ready') this.selectedHouse.set(result.chart.houses.find(h=>h.id===house)?.id ?? result.chart.houses[0]?.id ?? null);
    else this.selectedHouse.set(house);
    this.persistUiPreferences();
  }
  setMode(mode: ChartMode): void {
    this.pauseLiveSky();
    this.stopSkyHold();
    if(this.chartDataOutdated() && (mode==='transits' || mode==='synastry') && mode!==this.mode()) return;
    if (mode === 'natal' || mode === 'latitude' || mode === 'transits' || mode === 'synastry') {
      if((mode==='transits' || mode==='synastry') && mode===this.mode()) mode='natal';
      if(mode!==this.mode()) {this.overlay.set(null);this.archivedOverlayId.set('');this.overlayError.set(false);}
      this.transitBase.set(null);this.pendingSkyStep.set(null);this.navigationCalculationError.set(false);
      this.mode.set(mode);
      if(mode==='synastry') void this.refreshArchive();
      if(mode==='transits') void this.currentSky();
    }
  }
  selectOverlay(id: string): void {
    this.pauseLiveSky();
    this.archivedOverlayId.set('');
    const chart = this.sessionCharts().find(item => String(item.id) === id);
    this.overlay.set(chart && !this.chartDataOutdated() && !this.outdatedCharts.has(chart.result) && !this.ephemerisBusy() ? {chart: chart.result.chart, provider:chart.result.provider, utcIso: chart.utcIso, name: chart.name, sessionId: chart.id} : null);
    this.overlayError.set(false);
  }
  async selectArchivedOverlay(id:string):Promise<void> {
    this.pauseLiveSky();
    if(this.chartDataOutdated() || this.ephemerisBusy()) return;
    const active=this.chartResult(), state=this.archiveState();
    if(!id) {this.archivedOverlayId.set('');this.overlay.set(null);return;}
    if(this.overlayBusy() || this.calculating() || active?.kind!=='ready' || state?.kind!=='ready') return;
    const chart=state.charts.find(item=>item.id===id);
    if(!chart) return;
    const generation=this.startupGeneration, privacyEpoch=this.archivePrivacyEpoch, mode=this.mode(), origin=this.tab();
    this.overlayBusy.set(true);this.overlayError.set(false);
    try {
      const result=await calculateChart({utcIso:chart.utcIso,latMicro:chart.latMicro,lngMicro:chart.lngMicro});
      if(this.chartResult()!==active || this.destroyed || generation!==this.startupGeneration || privacyEpoch!==this.archivePrivacyEpoch || this.mode()!==mode || this.tab()!==origin) return;
      if(result.kind!=='ready') {this.overlayError.set(true);return;}
      this.archivedOverlayId.set(id);
      this.ownedOverlayId=chart.accountOwned===true ? id : '';
      this.overlay.set({chart:result.chart,provider:result.provider,utcIso:chart.utcIso,name:chart.name,sessionId:null});
    } finally {this.overlayBusy.set(false);}
  }
  async currentSky(): Promise<void> {
    this.pauseLiveSky();
    if(this.chartDataOutdated() || this.ephemerisBusy()) return;
    const place = this.chartPlace;
    const active = this.chartResult();
    const origin = this.tab();
    const mode = this.mode();
    const generation = this.startupGeneration;
    if (!place || active?.kind !== 'ready' || this.calculating() || this.overlayBusy()) return;
    this.overlayBusy.set(true);
    this.overlayError.set(false);
    try {
      const utcIso = new Date().toISOString();
      const result = await calculateChart({utcIso, latMicro: Math.round(Number(place.latitude) * 1e6), lngMicro: Math.round(Number(place.longitude) * 1e6)});
      if (this.chartResult() !== active || this.tab() !== origin || this.mode() !== mode || this.startupGeneration !== generation || this.destroyed) return;
      if (result.kind !== 'ready') { this.overlayError.set(true); return; }
      this.overlay.set({chart: result.chart, provider:result.provider, utcIso, name: this.locale() === 'it' ? 'Cielo attuale' : 'Current sky', sessionId: null});
      this.transitBase.set(this.overlay());
      this.archivedOverlayId.set('');
      this.mode.set('transits');
    } finally {this.overlayBusy.set(false);}
  }
  readonly tab = signal<Tab>('chart');
  readonly chartPanel = signal<ChartPanel>('chart');
  readonly locale = signal<Locale>(deviceLocale());
  readonly theme = signal<UiTheme>('light');
  readonly runtime = signal<string | null>(null);
  readonly navTabs: readonly ('chart'|'archive'|'settings')[] = ['chart', 'archive', 'settings'];
  readonly settingsPage=signal<SettingsPage|null>(null);
  private readonly navigationReady=signal(false);
  private restoringNavigation=false;
  private navigationState:NavigationState={tab:'chart',panel:'chart',setting:null,depth:0};
  private readonly navigationEffect=effect(()=>{
    const ready=this.navigationReady(), tab=this.tab(), panel=this.chartPanel(), setting=this.settingsPage();
    if(!ready || this.restoringNavigation) return;
    const current=this.navigationState;
    if(tab===current.tab && panel===current.panel && setting===current.setting) return;
    this.navigationState={tab,panel,setting,depth:current.depth+1};
    window.history.pushState({virgoNavigation:this.navigationState},'');
  });
  private readonly onNavigationPop=(event:PopStateEvent):void=>{
    const target=event.state?.virgoNavigation as NavigationState|undefined;
    if(!target || !Number.isInteger(target.depth) || target.depth<0 ||
      !(['chart','new-chart','archive','settings'] as string[]).includes(target.tab) ||
      !(['chart','latitude','planets','aspects','elements','kleroi','dodecatemoria','tools'] as string[]).includes(target.panel) ||
      (target.setting!==null && !SETTINGS_ENTRIES.some(entry=>entry.id===target.setting))) return;
    if(this.restoringNavigation) return;
    this.restoringNavigation=true;
    void (async()=>{
      try {
        // A completed or abandoned form is never resurrected from browser history.
        const tab=target.tab==='new-chart' && this.tab()!=='new-chart' ? 'archive' : target.tab;
        await this.navigate(tab);
        if(this.tab()===tab) {
          this.setChartPanel(target.panel);
          this.settingsPage.set(tab==='settings' ? target.setting : null);
          this.navigationState={tab,panel:this.chartPanel(),setting:this.settingsPage(),depth:target.depth};
          window.history.replaceState({virgoNavigation:this.navigationState},'');
        } else {
          // A busy operation or unconfirmed draft prevented leaving this screen.
          window.history.pushState({virgoNavigation:this.navigationState},'');
        }
      } catch {
        window.history.pushState({virgoNavigation:this.navigationState},'');
      } finally {
        this.restoringNavigation=false;
      }
    })();
  };
  readonly settingsQuery=signal('');
  readonly settingsResults=computed(()=>filterSettings(this.settingsQuery()));
  settingTitle(page:SettingsPage):string {const entry=SETTINGS_ENTRIES.find(item=>item.id===page);return entry ? entry[this.locale()] : '';}
  openSetting(page:SettingsPage):void {this.settingsPage.set(page);this.ephemerisResult.set('');}
  backFromSettings():void {
    if(this.navigationState.depth>0) window.history.back();
    else this.settingsPage.set(null);
  }
  readonly elementNames={it:{fire:'Fuoco',earth:'Terra',air:'Aria',water:'Acqua'},en:{fire:'Fire',earth:'Earth',air:'Air',water:'Water'}} as const;

  t(key: keyof typeof messages.it): string {
    return messages[this.locale()][key];
  }

  async navigate(tab: Tab): Promise<void> {
    if(this.ephemerisBusy()) return;
    if(this.tab()==='new-chart' && (this.calculating() || this.archiveBusy())) return;
    if(tab===this.tab()) {
      if(tab==='chart' && !this.chartResult() && !this.startupBusy()) void this.initializeStartup();
      return;
    }
    ++this.startupGeneration;
    this.startupBusy.set(false);
    this.stopSkyHold();
    this.pendingArchiveUpdate.set(false);this.electiveOpen.set(false);
    if(this.tab()==='new-chart' && tab!=='new-chart' && !await this.cancelNewChart()) return;
    if (tab !== 'chart') this.pauseLiveSky();
    this.tab.set(tab);
    if(tab==='chart' && !this.chartResult()) void this.initializeStartup();
    if(tab === 'settings') this.settingsPage.set(null);
    if(tab === 'archive' || tab === 'settings') { this.pendingArchiveDelete.set(null); void this.refreshArchive(); }
  }
  setChartPanel(panel:ChartPanel):void {
    if(this.ephemerisBusy()) return;
    if(panel==='latitude') {this.mode.set('latitude');this.overlay.set(null);this.archivedOverlayId.set('');}
    if(panel==='chart' && this.mode()==='latitude') this.mode.set('natal');
    this.chartPanel.set(panel);
  }
  retryStartup():void {if(!this.accountBusy()) void this.initializeStartup();}

  setStartup(mode:'sky'|'natal-transits',chartId:string|null=this.startup().chartId):void {
    if(mode==='natal-transits' && !chartId) return;
    const archive=this.archiveState();
    if(mode==='natal-transits' && (archive?.kind==='ready' ? !this.deviceLocalCharts().some(chart=>chart.id===chartId) :
      this.startup().mode!==mode || this.startup().chartId!==chartId)) return;
    const value:StartupPreference={mode,chartId};this.startup.set(value);
    const version=++this.startupWriteVersion;this.startupSaving.set(true);this.startupStorageError.set(false);
    this.startupWriteQueue=this.startupWriteQueue.then(()=>writeStartup(value),()=>writeStartup(value));
    void this.startupWriteQueue.then(ok=>{if(version===this.startupWriteVersion && !this.destroyed) {this.startupSaving.set(false);this.startupStorageError.set(!ok);}});
  }
  private async initializeStartup():Promise<void> {
    const ticket=++this.startupGeneration;
    const preferenceVersion=this.startupWriteVersion;
    const current=()=>!this.destroyed && ticket===this.startupGeneration && this.tab()==='chart';
    this.startupBusy.set(true);
    try {
      const stored=await readStartup();
      const preference=stored.kind==='ready' ? stored.preference : DEFAULT_STARTUP;
      if(!this.destroyed && this.startupWriteVersion===preferenceVersion) {
        this.startup.set(preference);this.startupStorageError.set(stored.kind!=='ready');
      }
      if(!current() || this.startupWriteVersion!==preferenceVersion) return;
      let chosen:SavedChartV1|undefined;
      if(preference.mode==='natal-transits' && preference.chartId) {
        const archive=await this.privateArchiveOperation({operation:'list'});
        if(!current() || this.startupWriteVersion!==preferenceVersion) return;
        this.archiveState.set(archive);
        if(archive.kind!=='ready') {
          this.tab.set('archive');return;
        }
        chosen=archive.charts.find(chart=>chart.id===preference.chartId && chart.accountOwned!==true);
        if(!chosen) {this.setStartup('sky',null);this.startupChartMissing.set(true);}
      }
      const place:ChartPlace=chosen ? {zone:chosen.timeZone,latitude:String(chosen.latMicro/1e6),longitude:String(chosen.lngMicro/1e6),label:chosen.placeName}
        : {zone:'Europe/Rome',latitude:'41.893',longitude:'12.483',label:'Roma'};
      const utcIso=preference.mode==='natal-transits' && chosen ? chosen.utcIso : new Date().toISOString();
      const result=await calculateChart({utcIso,latMicro:Math.round(Number(place.latitude)*1e6),lngMicro:Math.round(Number(place.longitude)*1e6)});
      if(!current()) return;
      if(result.kind!=='ready') {this.chartResult.set(result);return;}
      this.restoreSessionChart({id:0,name:chosen?.name ?? '',utcIso,place,result,house:null},true);
      if(this.chartResult()!==result) {this.chartResult.set({kind:'calculation_failed'});return;}
      this.chartIsSky.set(!chosen);this.chartPanel.set('chart');
      if(!chosen) {this.skyPlace={...place};this.toggleLiveSky(true);}
      if(preference.mode==='natal-transits' && chosen) {
        this.activeArchiveId.set(chosen.id);this.activeArchiveBaseline=archiveRecord(chosen);this.sessionName=chosen.name;
      }
    } catch {if(current()) this.chartResult.set({kind:'calculation_failed'});}
    finally {if(ticket===this.startupGeneration) this.startupBusy.set(false);}
  }

  async openCurrentSky():Promise<void> {
    if(this.ephemerisBusy() || this.calculating() || this.overlayBusy() || this.tab()!=='chart') return;
    if(this.chartIsSky()) {this.toggleLiveSky();return;}
    this.pauseLiveSky();this.stopSkyHold();this.skyReturnError.set(false);
    const generation=++this.startupGeneration, place={...this.skyPlace};
    const utcIso=new Date(Math.floor(Date.now()/1000)*1000).toISOString();
    this.calculating.set(true);
    try {
      const result=await calculateChart({utcIso,latMicro:Math.round(Number(place.latitude)*1e6),lngMicro:Math.round(Number(place.longitude)*1e6)});
      if(this.destroyed || generation!==this.startupGeneration || this.tab()!=='chart') return;
      if(result.kind!=='ready') {this.skyReturnError.set(true);return;}
      this.calculating.set(false);
      this.restoreSessionChart({id:0,name:'',utcIso,place,result,house:null},true);
      this.chartIsSky.set(true);this.chartPanel.set('chart');
      this.toggleLiveSky(true);
    } finally {this.calculating.set(false);}
  }

  toggleLiveSky(alreadyCurrent=false): void {
    if (this.liveSky()) { this.pauseLiveSky(); return; }
    if (this.destroyed || document.hidden || this.ephemerisBusy() || this.liveSkyBusy() || this.calculating() || this.overlayBusy() ||
        !this.chartPlace || this.chartResult()?.kind !== 'ready' || this.tab() !== 'chart') return;
    this.pendingSkyStep.set(null);
    this.navigationError.set(false);
    this.navigationCalculationError.set(false);
    this.liveSky.set(true);
    const generation = ++this.liveSkyGeneration;
    this.liveSkyTimer = setInterval(() => { void this.refreshLiveSky(generation); }, 33_000);
    if(!alreadyCurrent) void this.refreshLiveSky(generation);
  }
  pauseLiveSky(): void {
    if (!this.liveSky() && this.liveSkyTimer === undefined) return;
    ++this.liveSkyGeneration;
    this.liveSky.set(false);
    if (this.liveSkyTimer !== undefined) clearInterval(this.liveSkyTimer);
    this.liveSkyTimer = undefined;
  }
  private async refreshLiveSky(generation: number): Promise<void> {
    const place = this.chartPlace, active = this.chartResult();
    if (document.hidden) { this.pauseLiveSky(); return; }
    if (this.destroyed || !this.liveSky() || generation !== this.liveSkyGeneration ||
        this.tab() !== 'chart' || this.liveSkyBusy() || this.calculating() || this.overlayBusy() || !place || active?.kind !== 'ready') return;
    const epoch = Math.floor(Date.now() / 1000) * 1000;
    const local = instantToCivilExact(epoch, place.zone);
    if (!local) { this.pauseLiveSky(); this.navigationCalculationError.set(true); return; }
    const utcIso = new Date(epoch).toISOString();
    this.liveSkyBusy.set(true);
    try {
      const result = await calculateChart({utcIso, latMicro:Math.round(Number(place.latitude) * 1e6), lngMicro:Math.round(Number(place.longitude) * 1e6)});
      if (document.hidden) { this.pauseLiveSky(); return; }
      if (this.destroyed || !this.liveSky() || generation !== this.liveSkyGeneration ||
          this.tab() !== 'chart' || this.chartResult() !== active || this.chartPlace !== place) return;
      if (result.kind !== 'ready') { this.pauseLiveSky(); this.navigationCalculationError.set(true); return; }
      this.closeRelocation();
      this.setSkyTime(local, place);
      this.chartUtc.set(utcIso);
      this.selectedHouse.update(house => result.chart.houses.find(item => item.id === house)?.id ?? result.chart.houses[0]?.id ?? null);
      if (!result.chart.bodies.some(body => body.id === this.selectedPlanet())) this.selectedPlanet.set(null);
      this.overlay.set(null);
      this.overlayError.set(false);
      this.chartResult.set(result);
    } finally { this.liveSkyBusy.set(false); }
  }

  switchLocale(): void {
    if(!this.preferencesReady()) return;
    this.locale.update(value => value === 'it' ? 'en' : 'it');
    document.documentElement.lang = this.locale();
    this.persistUiPreferences();
  }
  setLocale(value:Locale):void {if(!this.preferencesReady()) return;this.locale.set(value);document.documentElement.lang=value;this.persistUiPreferences();}

  switchTheme(): void {
    if(!this.preferencesReady()) return;
    this.theme.update(value => value === 'dark' ? 'light' : 'dark');
    document.documentElement.dataset['theme'] = this.theme();
    this.persistUiPreferences();
  }
  setTheme(value:UiTheme):void {if(!this.preferencesReady()) return;this.theme.set(value);document.documentElement.dataset['theme']=value;this.persistUiPreferences();}

  private persistUiPreferences(): void {
    const snapshot={theme:this.theme(),locale:this.locale(),houseSystem:this.preferredHouse()};
    const version=++this.uiPreferenceVersion;this.uiPreferencesSaving.set(true);
    this.uiPreferenceQueue=this.uiPreferenceQueue.then(()=>writeDeviceUi(snapshot),()=>writeDeviceUi(snapshot));
    void this.uiPreferenceQueue.then(ok=>{if(!this.destroyed && version===this.uiPreferenceVersion) {this.uiPreferencesSaving.set(false);this.uiPreferencesError.set(!ok);}});
  }
  private persistChartPreferences():void {
    const snapshot=sanitizeChartSettings(this.chartSettings()),version=++this.chartPreferenceVersion;this.chartPreferencesSaving.set(true);
    this.chartPreferenceQueue=this.chartPreferenceQueue.then(()=>writeDeviceChart(snapshot),()=>writeDeviceChart(snapshot));
    void this.chartPreferenceQueue.then(ok=>{if(!this.destroyed && version===this.chartPreferenceVersion) {this.chartPreferencesSaving.set(false);this.chartPreferencesError.set(!ok);}});
  }
  retryDisplayPreferences():void {
    if(!this.preferencesReady()) return;
    if(this.uiPreferencesError()) this.persistUiPreferences();
    if(this.chartPreferencesError()) this.persistChartPreferences();
  }
  private async initializeDisplayPreferences():Promise<void> {
    const [ui,chart]=await Promise.all([readDeviceUi(),readDeviceChart()]);
    if(this.destroyed) return;
    this.theme.set(ui.value.theme);this.locale.set(ui.value.locale);this.preferredHouse.set(ui.value.houseSystem ?? 'placido');
    document.documentElement.lang=ui.value.locale;document.documentElement.dataset['theme']=ui.value.theme;
    this.chartSettings.set(chart.value);
    const result=this.chartResult();
    if(result?.kind==='ready' && ui.value.houseSystem && result.chart.houses.some(h=>h.id===ui.value.houseSystem)) this.selectedHouse.set(ui.value.houseSystem);
    this.uiPreferencesError.set(!ui.persisted);this.chartPreferencesError.set(!chart.persisted);
    this.preferencesReady.set(true);
    void this.initializeStartup();
    void this.refreshMoment();
  }

  ngOnInit(): void {
    void this.loadFixedStarDefaults();
    this.navigationState={tab:this.tab(),panel:this.chartPanel(),setting:this.settingsPage(),depth:0};
    window.history.replaceState({virgoNavigation:this.navigationState},'');
    window.addEventListener('popstate',this.onNavigationPop);
    this.navigationReady.set(true);
    void this.accountAction('status');
    document.addEventListener('visibilitychange', this.onVisibilityChange);
    window.addEventListener('online',this.onAccountOnline);
    void this.initializeDisplayPreferences();
    invoke<RuntimeInfo>('runtime_info')
      .then(info => {
        if (info.schema_version === 1 && info.mode === 'prototype') {
          this.runtime.set(info.platform);void this.refreshMoment();
        }
      })
      .catch(() => this.runtime.set(null)); // Expected in the browser.
  }
  ngOnDestroy(): void {
    this.navigationReady.set(false);
    window.removeEventListener('popstate',this.onNavigationPop);
    this.queueAccountForm();this.accountSavedForm.set(null);
    this.destroyed = true;
    ++this.accountEpoch;
    ++this.startupGeneration;this.stopSkyHold();
    this.ephemerisAbort?.abort();
    this.pauseLiveSky();
    document.removeEventListener('visibilitychange', this.onVisibilityChange);
    window.removeEventListener('online',this.onAccountOnline);
    this.clearAccountSyncTimer();
    clearTimeout(this.placeTimer);
    clearTimeout(this.relocationTimer);
    ++this.placeTicket;
    ++this.relocationTicket;
  }
}
