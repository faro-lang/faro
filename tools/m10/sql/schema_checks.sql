-- Compare the catalog before any DML. All fixture identifiers are lower case.
DO $schema$
DECLARE
    found_columns text[];
    found_constraints text[];
BEGIN
    SELECT array_agg(c.relname || '.' || a.attname || ':' || format_type(a.atttypid, a.atttypmod)
                     || ':' || a.attnotnull::text ORDER BY c.relname, a.attnum)
      INTO found_columns
      FROM pg_class c JOIN pg_attribute a ON c.oid = a.attrelid
     WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r'
       AND a.attnum > 0 AND NOT a.attisdropped;
    SELECT array_agg(conname || ':' || pg_get_constraintdef(oid) ORDER BY conname)
      INTO found_constraints
      FROM pg_constraint WHERE connamespace = 'public'::regnamespace;
    IF found_columns IS DISTINCT FROM ARRAY[{columns}]
       OR found_constraints IS DISTINCT FROM ARRAY[{constraints}] THEN
        RAISE EXCEPTION 'wrong schema % or constraints %', found_columns, found_constraints;
    END IF;
END
$schema$;
