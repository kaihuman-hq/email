// To do card on top of the Mail list: shows rows, a row opens its thread, the check completes the
// to-do with Undo, folding hides the rows, hidden in the To do view itself.
import { url } from './lib.mjs';

export async function todo({ page, check, seen, gone }) {
  await page.goto(url('list?view=needs-answer'));
  const card = page.getByTestId('todo-section').first();
  check('To do card on top of Mail', await seen(card));
  const rows = card.locator('[data-testid^=todo-row-]');
  check('To do card has rows', (await rows.count()) > 0);
  const id = (await rows.first().getAttribute('data-testid')).slice('todo-row-'.length);
  await rows.first().click();
  check('To do row opens the thread', await page.waitForURL(new RegExp(`thread/${id}`), { timeout: 6000 }).then(() => true, () => false));
  await page.goBack();
  await seen(card);
  await page.getByTestId(`todo-check-${id}`).first().click();
  check('check completes the to-do', await gone(page.getByTestId(`todo-row-${id}`)));
  const undo = page.getByText('Undo', { exact: true });
  check('complete has Undo', await seen(undo.last()));
  await undo.last().click();
  check('Undo makes it a to-do again', await seen(page.getByTestId(`todo-row-${id}`), 8000));
  await card.getByRole('button', { name: /^To do/ }).first().click();
  check('title folds the card', await gone(page.getByTestId(`todo-row-${id}`)));
  await card.getByRole('button', { name: /^To do/ }).first().click();
  await page.getByTestId('view-pill-todos').first().click();
  check('no To do card in the To do view', await gone(page.getByTestId('todo-section')));
  await page.getByTestId('view-pill-needs-answer').first().click(); // the last view is remembered
  await seen(page.getByTestId('todo-section'));
}
