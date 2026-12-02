/** Two short notes, made on the spot so there is no file to ship. */
export function chime(happy: boolean): void {
  const ctx = new AudioContext();
  const notes = happy ? [659, 988] : [330, 247];
  notes.forEach((hz, i) => {
    const t = ctx.currentTime + 0.02 + i * 0.13;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.frequency.value = hz;
    gain.gain.setValueAtTime(0, t);
    gain.gain.linearRampToValueAtTime(0.16, t + 0.012);
    gain.gain.exponentialRampToValueAtTime(0.001, t + 0.35);
    osc.connect(gain).connect(ctx.destination);
    osc.start(t);
    osc.stop(t + 0.36);
  });
  setTimeout(() => void ctx.close(), 900);
}
