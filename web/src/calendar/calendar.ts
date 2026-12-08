// The calendar chunk: grid, editing and their CSS (loaded by `view.ts`).
import './calendar.css';
import './editor.css';
import { initCalendar } from './grid.ts';
import { initCalendarEdit } from './actions.ts';

export { calendarCommand } from './grid.ts';

initCalendar();
initCalendarEdit();
