CREATE USER httpgres_a WITH PASSWORD 'password_a';
CREATE USER httpgres_b WITH PASSWORD 'password_b';
CREATE DATABASE db_a OWNER httpgres_a;
CREATE DATABASE db_b OWNER httpgres_b;
