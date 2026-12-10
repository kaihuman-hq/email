// Confirm dialog (count + danger button), shared by bulk, proposals and projects.
export function confirmDialog(text: string, ok: string, danger: boolean): Promise<boolean> {
  return new Promise((resolve) => {
    const dlg = document.createElement('dialog');
    dlg.className = 'confirm-all';
    const p = document.createElement('p');
    p.textContent = text;
    const cancel = document.createElement('button');
    cancel.type = 'button';
    cancel.className = 'btn';
    cancel.textContent = 'Cancel';
    const go = document.createElement('button');
    go.type = 'button';
    go.className = danger ? 'btn btn-primary btn-danger' : 'btn btn-primary';
    go.textContent = ok;
    const foot = document.createElement('div');
    foot.className = 'confirm-foot';
    foot.append(cancel, go);
    dlg.append(p, foot);
    document.body.append(dlg);
    const end = (v: boolean) => { dlg.close(); dlg.remove(); resolve(v); };
    cancel.onclick = () => end(false);
    go.onclick = () => end(true);
    dlg.addEventListener('cancel', (e) => { e.preventDefault(); end(false); });
    dlg.showModal();
    cancel.focus();
  });
}
