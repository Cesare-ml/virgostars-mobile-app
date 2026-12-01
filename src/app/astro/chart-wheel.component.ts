import { AfterViewInit, Component, ElementRef, EventEmitter, Input, NgZone, OnChanges, OnDestroy, Output, SimpleChanges, ViewChild, inject, signal } from '@angular/core';
import { defaultOpzioniGrafico, GestoreImmagini, GraficoRenderService, TemaRender } from 'grafici-astrologici';
import { Camera, Mesh, MeshBasicMaterial, Object3D, Vector3 } from 'three';
import type { ChartProviderV1, ChartSnapshotV1, HouseSystemId } from '../native/chart-calculation-contract';
import { nextPlanetSelection } from './planet-selection';
import { buildTemaRenderData } from './tema-render-data';
import {ASPECT_DEFINITIONS, AXIS_IDS, POINT_IDS, type ChartSettings} from '../chart-settings';
import {applyChartSettings} from './render-options';
import {sharpenCanvas, transparentChartBackground} from './canvas-resolution';
import type {UiTheme} from '../ui-preferences';
import type {FixedStarMarker} from 'grafici-astrologici';
import {applyWheelKleroi} from './kleroi-wheel';
import type {LotRow} from './chart-lots';
import {applyArabicWheel,type ArabicWheelSelection} from './arabic-wheel';

export type ChartMode = 'natal' | 'latitude' | 'transits' | 'synastry';
export type OverlayChart = Readonly<{chart: ChartSnapshotV1; utcIso: string; provider:ChartProviderV1}>;
type PlanetInteraction = Readonly<{type: string; planet: {layer: string; name: string}}>;
type OptionalPlanetInteractions = {
  highlightPlanet?: (target: {layer: 'natal'; name: string} | null) => void;
  setPlanetInteractionListener?: (listener: ((event: PlanetInteraction) => void) | null) => void;
};

@Component({
  selector: 'vs-chart-wheel', standalone: true,
  template: `<section class="wheel">
    <div class="chart-viewport" tabindex="0" [attr.aria-label]="locale === 'it' ? 'Area scorrevole della carta' : 'Scrollable chart area'">
      <div class="chart-surface" [attr.data-theme]="theme" [style.width.%]="zoomLevels[zoomIndex()] * 100">
        <img class="solar-resonator" src="assets/img/risuonatore-solare-vetro-satinato.png" alt="" aria-hidden="true" [style.visibility]="hasRendered() ? 'visible' : 'hidden'">
        <canvas #surface [style.visibility]="hasRendered() ? 'visible' : 'hidden'" [attr.aria-label]="locale === 'it' ? 'Carta astrologica' : 'Astrological chart'"></canvas>
      </div>
    </div>
    @if (state() === 'loading' && !hasRendered()) { <p role="status">{{ locale === 'it' ? 'Disegno della carta…' : 'Drawing chart…' }}</p> }
    @if (state() === 'error') { <p role="alert">{{ locale === 'it' ? 'Grafico non disponibile. Verifica che il sistema di case sia disponibile per entrambi i temi.' : 'Chart unavailable. Check that the house system is available for both charts.' }}</p> }
    @if (showHouseSelector && chart.houses.length) {
      <label>{{ locale === 'it' ? 'Sistema di case' : 'House system' }}
        <select [value]="selectedHouse()" [disabled]="state() === 'loading' || !housePreferenceReady" (change)="changeHouse($any($event.target).value)">
          @for (house of chart.houses; track house.id) { <option [value]="house.id">{{ house.id }}</option> }
        </select>
      </label>
    }
    <ng-content select="[sky-controls]" />
    <div class="zoom-controls" role="group" [attr.aria-label]="locale === 'it' ? 'Ingrandimento della carta' : 'Chart zoom'">
      <button type="button" [disabled]="zoomIndex() === 0" (click)="zoomIndex.set(zoomIndex() - 1)" [attr.aria-label]="locale === 'it' ? 'Riduci carta' : 'Zoom out'">−</button>
      <span aria-live="polite">{{ zoomLevels[zoomIndex()] * 100 }}%</span>
      <button type="button" [disabled]="zoomIndex() === zoomLevels.length - 1" (click)="zoomIndex.set(zoomIndex() + 1)" [attr.aria-label]="locale === 'it' ? 'Ingrandisci carta' : 'Zoom in'">+</button>
      <button type="button" [disabled]="zoomIndex() === 0" (click)="zoomIndex.set(0)">{{ locale === 'it' ? 'Adatta' : 'Fit' }}</button>
    </div>
    </section>`,
  styles: [`.wheel { margin: 20px 0; text-align:center; } .chart-viewport { width:100%; max-width:440px; aspect-ratio:1; overflow:auto; margin:auto; } .chart-surface { position:relative; aspect-ratio:1; } canvas { position:relative; width:100%; aspect-ratio:1; display:block; } .solar-resonator { position:absolute; left:50%; top:50%; width:38%; height:auto; transform:translate(-50%,-50%); opacity:.18; pointer-events:none; } .chart-surface[data-theme='light'] .solar-resonator { filter:brightness(0); opacity:.13; } .zoom-controls { display:flex; justify-content:center; align-items:center; flex-wrap:wrap; gap:8px; margin:12px 0; } .zoom-controls button { min-width:44px; min-height:44px; padding:8px 12px; color:var(--text,#fff); background:var(--surface,#151d30); border:1px solid var(--border,#57617b); border-radius:9px; } button:disabled { opacity:.45; } .zoom-controls span { min-width:48px; font-size:14px; } p { font-size:12px; color:var(--accent,#e5c895); } label { display:grid; gap:8px; text-align:left; margin-bottom:16px; font-size:14px; } select { width:100%; padding:12px; color:var(--text,#fff); background:var(--surface,#151d30); border:1px solid var(--border,#57617b); border-radius:9px; }`],
})
export class ChartWheelComponent implements AfterViewInit, OnChanges, OnDestroy {
  @Input({required:true}) chart!: ChartSnapshotV1;
  @Input({required:true}) utcIso!: string;
  @Input() locale: 'it' | 'en' = 'it';
  @Input() theme: UiTheme = 'dark';
  @Input() activeHouse: HouseSystemId | null = null;
  @Input() housePreferenceReady = true;
  @Input() showHouseSelector = false;
  @Input() activePlanet: string | null = null;
  @Input({required:true}) settings!: ChartSettings;
  @Input() mode: ChartMode = 'natal';
  @Input() overlay: OverlayChart | null = null;
  @Input() fixedStars:readonly FixedStarMarker[] = [];
  @Input() selectedFixedStarId:number|null = null;
  @Input() dodecatemoria = false;
  @Input() dodecatemoriaPoint = 'tutti';
  @Input() kleroi:readonly LotRow[] = [];
  @Input() arabicPart:ArabicWheelSelection|null = null;
  @Output() readonly houseChange = new EventEmitter<HouseSystemId>();
  @Output() readonly planetChange = new EventEmitter<string | null>();
  @Output() readonly fixedStarSelect = new EventEmitter<number>();
  @ViewChild('surface', {static:true}) surface!: ElementRef<HTMLCanvasElement>;
  readonly state = signal<'loading' | 'ready' | 'error'>('loading');
  readonly hasRendered = signal(false);
  readonly interactionsAvailable = signal(false);
  readonly selectedHouse = signal<HouseSystemId | ''>('');
  readonly zoomLevels = [1, 1.25, 1.5, 2, 2.5, 3];
  readonly zoomIndex = signal(0);
  private readonly renderer = new GraficoRenderService() as GraficoRenderService & OptionalPlanetInteractions;
  private readonly zone=inject(NgZone);
  private readonly motionPreference=typeof window.matchMedia==='function' ? window.matchMedia('(prefers-reduced-motion: reduce)') : null;
  private projectionTimer?:ReturnType<typeof setInterval>;
  private disposed = false;
  private initialized = false;
  private revision = 0;
  private resizeObserver?: ResizeObserver;
  private resizeTimer?: ReturnType<typeof setTimeout>;
  private contextLost = false;
  private updateResolution = ():void => {
    if (!this.disposed && this.initialized && !this.contextLost) sharpenCanvas(this.renderer,this.surface.nativeElement,window.devicePixelRatio);
  };
  private readonly onWindowResize = ():void => {
    clearTimeout(this.resizeTimer);
    // The shared renderer has its own 150 ms resize handler which resets DPR.
    this.resizeTimer=setTimeout(this.updateResolution,220);
  };
  private readonly onContextLost = (event: Event): void => {
    event.preventDefault();
    ++this.revision;
    this.stopProjectionRepaint();
    this.contextLost = true;
    this.hasRendered.set(false);
    if (!this.disposed) this.state.set('loading');
  };
  private readonly onContextRestored = (): void => {
    this.contextLost = false;
    if (!this.disposed) void this.render();
  };

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['activePlanet'] && this.initialized && !this.disposed) this.syncPlanetFocus();
    if (changes['selectedFixedStarId'] && this.initialized && !this.disposed) this.syncStarFocus();
    if (this.initialized && !this.disposed) {
      const active=this.chart.houses.find(h=>h.id===this.activeHouse);
      const houseChanged=!!active && active.id!==this.selectedHouse() && !!(changes['activeHouse'] || changes['chart']);
      if(houseChanged) this.selectedHouse.set(active!.id);
      if (!this.chart.houses.some(h => h.id === this.selectedHouse())) this.selectedHouse.set(this.chart.houses.find(h=>h.id==='placido')?.id ?? this.chart.houses[0]?.id ?? '');
      if(houseChanged || changes['chart'] || changes['utcIso'] || changes['settings'] || changes['mode'] || changes['overlay'] || changes['theme'] || changes['fixedStars'] || changes['dodecatemoria'] || changes['dodecatemoriaPoint'] || changes['kleroi'] || changes['arabicPart']) void this.render();
    }
  }
  private syncPlanetFocus(): void {
    const name = this.activePlanet;
    if (typeof this.renderer.highlightPlanet === 'function') this.renderer.highlightPlanet(name && this.chart.bodies.some(body => body.id === name) ? {layer:'natal',name} : null);
  }
  private syncStarFocus():void {
    const scene=(this.renderer as unknown as {scene?:Object3D}).scene;
    if(!scene) return;
    scene.traverse(object=>{
      if(!(object instanceof Mesh) || !Number.isSafeInteger(object.userData?.['fixedStarId']) || !(object.material instanceof MeshBasicMaterial)) return;
      const selected=object.userData['fixedStarId']===this.selectedFixedStarId;
      object.scale.setScalar(selected ? 2.2 : 1);
      object.material.color.setHex(selected ? (this.theme==='light' ? 0xb33217 : 0xffffff) : 0xe5b744);
    });
    this.renderer.render();
  }
  private onPlanetInteraction = (event: PlanetInteraction): void => {
    if (this.disposed || this.state() !== 'ready' || event.type !== 'click' || event.planet.layer !== 'natal') return;
    const name = event.planet.name;
    const next = nextPlanetSelection(this.chart.bodies, this.activePlanet, name);
    if (next !== this.activePlanet) this.planetChange.emit(next);
  };
  private starTouchStart:{id:number;x:number;y:number}|null=null;
  private readonly onStarTouchStart = (event:PointerEvent):void => {
    if(event.pointerType==='touch') this.starTouchStart={id:event.pointerId,x:event.clientX,y:event.clientY};
  };
  private readonly onStarTouch = (event:PointerEvent):void => {
    const start=this.starTouchStart;this.starTouchStart=null;
    if(event.pointerType!=='touch' || !start || start.id!==event.pointerId ||
      Math.hypot(event.clientX-start.x,event.clientY-start.y)>10 || !this.fixedStars.length) return;
    const {scene,camera}=this.renderer as unknown as {scene?:Object3D;camera?:Camera};
    if(!scene || !camera) return;
    const rect=this.surface.nativeElement.getBoundingClientRect();
    if(rect.width<=0 || rect.height<=0) return;
    scene.updateMatrixWorld(true);camera.updateMatrixWorld(true);
    let closest=18,id:number|null=null;
    scene.traverse(object=>{
      const candidate=object.userData?.['fixedStarId'];
      if(!Number.isSafeInteger(candidate)) return;
      const point=object.getWorldPosition(new Vector3()).project(camera);
      if(point.z < -1 || point.z > 1) return;
      const distance=Math.hypot(rect.left+(point.x+1)*rect.width/2-event.clientX,
        rect.top+(1-point.y)*rect.height/2-event.clientY);
      if(distance<closest) {closest=distance;id=candidate;}
    });
    if(id!==null) this.fixedStarSelect.emit(id);
  };
  ngAfterViewInit(): void {
    this.interactionsAvailable.set(typeof this.renderer.highlightPlanet === 'function' && typeof this.renderer.setPlanetInteractionListener === 'function');
    const first = this.chart.houses[0];
    if (!first) { this.state.set('error'); return; }
    const selected = this.chart.houses.find(house => house.id === this.activeHouse);
    this.selectedHouse.set(selected?.id ?? this.chart.houses.find(house=>house.id==='placido')?.id ?? first.id);
    void this.render();
  }
  ngOnDestroy(): void {
    this.disposed = true;
    this.stopProjectionRepaint();
    ++this.revision;
    this.resizeObserver?.disconnect();
    clearTimeout(this.resizeTimer);
    window.removeEventListener('resize',this.onWindowResize);
    const canvas = this.surface.nativeElement;
    canvas.removeEventListener('webglcontextlost', this.onContextLost);
    canvas.removeEventListener('webglcontextrestored', this.onContextRestored);
    canvas.removeEventListener('pointerup', this.onStarTouch);
    canvas.removeEventListener('pointerdown', this.onStarTouchStart);
    this.renderer.setFixedStarHoverListener(null);
    if (typeof this.renderer.setPlanetInteractionListener === 'function') this.renderer.setPlanetInteractionListener(null);
    this.renderer.ngOnDestroy();
  }
  changeHouse(id: string): void {
    if (this.disposed || this.state() === 'loading' || !this.chart.houses.some(house => house.id === id)) return;
    if (id === this.selectedHouse()) return;
    this.selectedHouse.set(id as HouseSystemId);
    this.houseChange.emit(id as HouseSystemId);
    void this.render();
  }

  private sceneInputs() {
    const data = buildTemaRenderData(this.chart, this.utcIso);
    if (!data || !this.selectedHouse()) throw new Error('No house system available');
    const options = structuredClone(defaultOpzioniGrafico);
    const appearance = this.theme;
    options.settaggi.skin_id = appearance === 'light' ? 'light' : 'dark';
    options.temaGrafico = appearance === 'light' ? 'light' : 'dark';
    options.settaggi.domificazione_selezionata = this.selectedHouse();
    const mode = this.mode;
    const overlayData = this.overlay ? buildTemaRenderData(this.overlay.chart, this.overlay.utcIso) : null;
    if ((mode === 'transits' || mode === 'synastry') && !overlayData) throw new Error('No comparison chart available');
    if (mode === 'synastry' && overlayData && !overlayData.houses[this.selectedHouse()]) throw new Error('House system unavailable for comparison chart');
    options.mostraTransiti = mode === 'transits';
    options.mostraSinastria = mode === 'synastry';
    if(this.dodecatemoria && (mode==='natal' || mode==='transits')) {
      options.dodecatemoriAttivi=true;
      options.dodecatemore=this.dodecatemoriaPoint;
    }
    applyChartSettings(options, data.planets, this.settings, {aspects: ASPECT_DEFINITIONS, axes: AXIS_IDS, points: POINT_IDS});
    const chart = Object.assign(new TemaRender(), data);
    if((mode==='natal' || mode==='transits') && this.arabicPart)
      applyArabicWheel(chart,options,data.houses[this.selectedHouse()],this.arabicPart);
    if(mode==='natal') applyWheelKleroi(chart,options,this.kleroi);
    if(mode==='natal' && this.fixedStars.length) chart.fixedStars=this.fixedStars;
    const none = null as unknown as TemaRender;
    return {chart, none, comparison: overlayData ? Object.assign(new TemaRender(), overlayData) : none, options, mode, appearance};
  }

  private async render(): Promise<void> {
    const ticket = ++this.revision;
    this.stopProjectionRepaint();
    this.state.set('loading');
    try {
      if (!this.initialized) {
        GestoreImmagini.configurePublicAssetsBase('/assets/');
        const canvas = this.surface.nativeElement;
        canvas.addEventListener('webglcontextlost', this.onContextLost);
        canvas.addEventListener('webglcontextrestored', this.onContextRestored);
        if (this.interactionsAvailable()) this.renderer.setPlanetInteractionListener?.(this.onPlanetInteraction);
        this.renderer.inizializzaGraficoRender(this.surface, {x:800, y:800});
        this.renderer.setFixedStarHoverListener(id=>{
          if(id!==null && !this.disposed) this.zone.run(()=>this.fixedStarSelect.emit(id));
        });
        canvas.addEventListener('pointerup',this.onStarTouch);
        canvas.addEventListener('pointerdown',this.onStarTouchStart);
        this.syncPlanetFocus();
        this.initialized = true;
        if (typeof ResizeObserver !== 'undefined') {
          this.resizeObserver=new ResizeObserver(this.updateResolution);
          this.resizeObserver.observe(canvas);
        }
        window.addEventListener('resize',this.onWindowResize);
      }
      const {chart, comparison, none, options, mode} = this.sceneInputs();
      await this.renderer.disegnaScena(chart, mode === 'transits' ? comparison : none,
        mode === 'synastry' ? comparison : none, mode === 'latitude' ? 'latitudini' : 'carta-astrale', options);
      if (!this.disposed && ticket === this.revision) { transparentChartBackground(this.renderer); this.updateResolution(); this.syncPlanetFocus(); this.syncStarFocus(); this.hasRendered.set(true); this.state.set('ready'); this.startProjectionRepaint(); }
    } catch {
      if (!this.disposed && ticket === this.revision) this.state.set('error');
    }
  }
  private stopProjectionRepaint():void {
    if(this.projectionTimer!==undefined) clearInterval(this.projectionTimer);
    this.projectionTimer=undefined;
  }
  private startProjectionRepaint():void {
    if(!this.dodecatemoria || this.dodecatemoriaPoint==='tutti' || (this.mode!=='natal' && this.mode!=='transits')) return;
    this.zone.runOutsideAngular(()=>{this.projectionTimer=setInterval(()=>{
      if(!this.disposed && !this.contextLost && !document.hidden && !this.motionPreference?.matches && this.state()==='ready') this.renderer.render();
    },100);});
  }
}
