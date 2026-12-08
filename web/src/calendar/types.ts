// JSON shapes of the calendar API (`docs/workflow-api.md`, "Calendar").

export type RsvpStatus = '' | 'needsAction' | 'accepted' | 'declined' | 'tentative';

export interface Attendee {
  email: string;
  name: string;
  status: RsvpStatus;
  optional: boolean;
  me: boolean;
}

export interface CalEvent {
  id: string;
  etag: string;
  recurring_id: string | null;
  ical_uid: string;
  all_day: boolean;
  start_ts: number;
  end_ts: number;
  start_date: string | null;
  end_date: string | null;
  tz: string;
  status: 'confirmed' | 'tentative' | 'cancelled';
  summary: string;
  location: string;
  description: string;
  html_link: string;
  meet_link: string;
  organizer: string;
  is_organizer: boolean;
  my_status: RsvpStatus;
  attendees: Attendee[];
  rrule: string[];
  color: string;
}

export interface EventsResponse {
  connected: boolean;
  writable: boolean;
  tz?: string;
  synced_at?: number;
  stale?: boolean;
  events: CalEvent[];
}
