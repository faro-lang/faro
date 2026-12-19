DO $foreign_key$
DECLARE
    result text := '00000';
    failed_constraint text := '';
    survivors integer;
BEGIN
    INSERT INTO inventory_holds (hold_id) VALUES ('held');
    BEGIN
        INSERT INTO orders (order_id, hold_id)
        VALUES ('00000000-0000-0000-0000-000000000001', '{hold}');
    EXCEPTION WHEN foreign_key_violation THEN
        GET STACKED DIAGNOSTICS result = RETURNED_SQLSTATE, failed_constraint = CONSTRAINT_NAME;
    END;
    SELECT count(*) INTO survivors FROM orders;
    IF (result, failed_constraint, survivors) IS DISTINCT FROM ('{state}'::text, '{constraint}'::text, {count}) THEN
        RAISE EXCEPTION 'unexpected FK outcome % % %', result, failed_constraint, survivors;
    END IF;
END
$foreign_key$;
