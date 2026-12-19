DO $duplicate$
DECLARE
    result text := '00000';
    failed_constraint text := '';
    survivors integer;
BEGIN
    INSERT INTO "{table}" ("{key}", "{value}") VALUES ('first', 'same');
    BEGIN
        INSERT INTO "{table}" ("{key}", "{value}") VALUES ('second', '{second}');
    EXCEPTION WHEN unique_violation THEN
        GET STACKED DIAGNOSTICS result = RETURNED_SQLSTATE, failed_constraint = CONSTRAINT_NAME;
    END;
    SELECT count(*) INTO survivors FROM "{table}";
    IF (result, failed_constraint, survivors) IS DISTINCT FROM ('{state}'::text, '{constraint}'::text, {count}) THEN
        RAISE EXCEPTION 'unexpected duplicate outcome % % %', result, failed_constraint, survivors;
    END IF;
END
$duplicate$;
