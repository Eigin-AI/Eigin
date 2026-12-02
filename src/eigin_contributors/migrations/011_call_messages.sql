CREATE TABLE call_messages (
  id uuid PRIMARY KEY,
  call_slug text NOT NULL,
  subject text NOT NULL,
  markdown text NOT NULL,
  html text NOT NULL,
  sender text NOT NULL,
  audience jsonb NOT NULL,
  source_audience jsonb NOT NULL,
  creator text NOT NULL,
  superseded boolean NOT NULL DEFAULT false,
  tested boolean NOT NULL DEFAULT false,
  confirmed boolean NOT NULL DEFAULT false,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE call_message_deliveries (
  id uuid PRIMARY KEY,
  message_id uuid NOT NULL REFERENCES call_messages(id),
  address text NOT NULL,
  test_actor text,
  is_test boolean NOT NULL DEFAULT false,
  status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','submitting','accepted','rejected','uncertain')),
  provider_id text,
  updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX call_message_recipient ON call_message_deliveries(message_id, lower(address)) WHERE NOT is_test;
