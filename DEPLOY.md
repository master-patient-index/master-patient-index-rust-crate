# Master Patient Index - Deployment Guide

This guide covers deploying the Master Patient Index (MPI) system using Podman and Podman Compose.

## Table of Contents

- [Prerequisites](#prerequisites)
- [Quick Start (Development)](#quick-start-development)
- [Production Deployment](#production-deployment)
- [Testing Deployment](#testing-deployment)
- [Configuration](#configuration)
- [Database Migrations](#database-migrations)
- [Monitoring](#monitoring)
- [Troubleshooting](#troubleshooting)

## Prerequisites

### Required Software

- **Podman**: Version 4.6 or later, rootless
- **podman-compose**: Version 1.1 or later

### Verify Installation

```bash
podman --version
podman-compose --version
```

## Quick Start (Development)

### 1. Clone Repository

```bash
git clone https://github.com/your-org/master-patient-index-rust-crate.git
cd master-patient-index-rust-crate
```

### 2. Configure Environment

```bash
# Copy example environment file
cp .env.example .env

# Edit configuration as needed
nano .env
```

### 3. Build and Start Services

```bash
# Build the MPI server image
podman-compose build

# Start all services (PostgreSQL + MPI Server)
podman-compose up -d

# View logs
podman-compose logs -f mpi-server
```

### 4. Run Database Migrations

The schema is the SQL files under `migrations/`. From the project directory:

```bash
for f in migrations/*/up.sql; do
  podman-compose exec -T postgres psql -U mpi_user -d mpi -v ON_ERROR_STOP=1 < "$f"
done
```

### 5. Verify Deployment

```bash
# Check service health
curl http://localhost:8080/api/health

# Expected response:
# {
#   "status": "healthy",
#   "service": "master-patient-index",
#   "version": "0.1.0"
# }
```

### 6. Access Services

- **MPI API**: http://localhost:8080/api
- **Swagger UI**: http://localhost:8080/swagger-ui
- **pgAdmin** (optional): http://localhost:5050

To enable pgAdmin:
```bash
podman-compose --profile tools up -d
```

## Production Deployment

### 1. Prepare Production Environment

```bash
# Copy production environment template
cp .env.production.example .env.production

# Edit with production values
nano .env.production
```

**IMPORTANT**: Update the following in `.env.production`:
- `DATABASE_URL` - Use strong password and SSL connection
- `POSTGRES_PASSWORD` - Use cryptographically strong password
- `RUST_LOG` - Set to `info` for production

### 2. Build Production Image

```bash
# Build with production optimizations
podman build --format docker -t mpi-server:latest .

# Tag for registry
podman tag mpi-server:latest your-registry.com/master_patient_index-server:v1.0.0
```

### 3. Push to Container Registry

```bash
# Login to your container registry
podman login your-registry.com

# Push image
podman push your-registry.com/master_patient_index-server:v1.0.0
```

### 4. Deploy to Production Server

```bash
# SSH to production server
ssh production-server

# Pull latest image
podman pull your-registry.com/master_patient_index-server:v1.0.0

# Start with production compose file
podman-compose -f podman-compose.production.yml up -d
```

### 5. Production Checklist

- [ ] Use SSL/TLS for database connections (`sslmode=require`)
- [ ] Use strong, unique passwords for all services
- [ ] Configure firewall rules (only expose necessary ports)
- [ ] Set up database backups
- [ ] Configure log aggregation
- [ ] Set up monitoring and alerting
- [ ] Use volume mounts for persistent data
- [ ] Enable container restart policies
- [ ] Configure resource limits (CPU, memory)
- [ ] Set up health checks

## Testing Deployment

Run the full test suite using Podman Compose:

```bash
# Build test image and run tests
podman-compose -f podman-compose.test.yml up --build \
  --abort-on-container-exit --exit-code-from test-runner

# View test results
podman-compose -f podman-compose.test.yml logs test-runner

# Clean up test containers
podman-compose -f podman-compose.test.yml down -v
```

### Expected Test Output

```
Running unit tests...
test result: ok. 24 passed; 0 failed; 0 ignored; 0 measured

Running integration tests...
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured
```

## Configuration

### Environment Variables

All configuration is done via environment variables. See `.env.example` for complete list.

#### Database

```bash
DATABASE_URL=postgresql://user:password@host:5432/database
DATABASE_MAX_CONNECTIONS=10
DATABASE_MIN_CONNECTIONS=2
```

#### Server

```bash
SERVER_HOST=0.0.0.0
SERVER_PORT=8080
# The default in a release build. Production refuses a database URL that does
# not demand TLS (sslmode=require or stronger), unless DB_ALLOW_INSECURE=true.
APP_ENV=production
# Browser origins that may call the API from elsewhere. None by default.
# CORS_ALLOWED_ORIGINS=https://app.example.org
```

#### Search Engine

```bash
SEARCH_INDEX_PATH=/app/data/search_index
```

#### Matching Algorithm

```bash
MATCHING_THRESHOLD=0.7
MATCHING_NAME_WEIGHT=0.4
MATCHING_DOB_WEIGHT=0.3
MATCHING_GENDER_WEIGHT=0.1
MATCHING_ADDRESS_WEIGHT=0.2
```

#### Logging

```bash
RUST_LOG=info
RUST_BACKTRACE=0
```

### Podman Compose Profiles

#### Default Profile

Starts only essential services (PostgreSQL + MPI Server):

```bash
podman-compose up -d
```

#### Tools Profile

Includes pgAdmin for database management:

```bash
podman-compose --profile tools up -d
```

## Database Migrations

The schema is the SQL files under `migrations/`, one directory per change with an
`up.sql` and a `down.sql`. Apply them in order with `psql`.

### Running Migrations

Against the database in the Compose stack:

```bash
for f in migrations/*/up.sql; do
  podman-compose exec -T postgres psql -U mpi_user -d mpi -v ON_ERROR_STOP=1 < "$f"
done
```

Against any other database:

```bash
for f in migrations/*/up.sql; do
  psql "$DATABASE_URL" -v ON_ERROR_STOP=1 --file "$f"
done
```

### Creating New Migrations

Add `migrations/<timestamp>_<name>/` with an `up.sql` and a `down.sql`.

## Monitoring

### Health Checks

The MPI server includes a health check endpoint:

```bash
curl http://localhost:8080/api/health
```

### Podman Health Checks

Health checks are configured in `podman-compose.yml`:

```bash
# View container health status
podman-compose ps

# View health check logs
podman inspect mpi-server --format='{{json .State.Health}}'
```

### Logs

```bash
# View all logs
podman-compose logs

# Follow logs
podman-compose logs -f

# View specific service logs
podman-compose logs mpi-server
podman-compose logs postgres

# View last 100 lines
podman-compose logs --tail=100 mpi-server
```

### Metrics

TODO: Implement Prometheus metrics endpoint

### Resource Usage

```bash
# View resource usage
podman stats

# View resource usage for specific container
podman stats mpi-server
```

## Troubleshooting

### Container Won't Start

**Check logs**:
```bash
podman-compose logs mpi-server
```

**Common issues**:
- Database not ready: Wait for PostgreSQL health check
- Missing environment variables: Check `.env` file
- Port already in use: Change `MPI_PORT` in `.env`

### Database Connection Issues

**Test database connectivity**:
```bash
podman-compose exec postgres psql -U mpi_user -d mpi -c "SELECT 1;"
```

**Common issues**:
- Wrong credentials: Check `DATABASE_URL` matches PostgreSQL settings
- Network issues: Ensure containers are on same network
- PostgreSQL not ready: Check PostgreSQL health status

### Migration Failures

**Reset database** (CAUTION: Destroys all data):
```bash
podman-compose down -v
podman-compose up -d postgres
# Wait for PostgreSQL to be ready
podman-compose exec postgres psql -U mpi_user -d mpi
# Inside psql:
DROP SCHEMA public CASCADE;
CREATE SCHEMA public;
\q
# Run migrations
for f in migrations/*/up.sql; do
  podman-compose exec -T postgres psql -U mpi_user -d mpi -v ON_ERROR_STOP=1 < "$f"
done
```

### Search Index Issues

**Reset search index**:
```bash
podman-compose exec mpi-server rm -rf /app/data/search_index/*
podman-compose restart mpi-server
```

### High Memory Usage

**Adjust connection pool sizes**:
```bash
# In .env
DATABASE_MAX_CONNECTIONS=5
DATABASE_MIN_CONNECTIONS=1
```

**Set Podman memory limits**:
```yaml
# In podman-compose.yml
services:
  mpi-server:
    deploy:
      resources:
        limits:
          memory: 512M
```

### Port Conflicts

**Change exposed ports**:
```bash
# In .env
MPI_PORT=8081
POSTGRES_PORT=5433
PGADMIN_PORT=5051
```

## Backup and Recovery

### Database Backup

```bash
# Create backup
podman-compose exec postgres pg_dump -U mpi_user mpi > backup-$(date +%Y%m%d).sql

# Restore from backup
podman-compose exec -T postgres psql -U mpi_user mpi < backup-20231228.sql
```

### Search Index Backup

```bash
# Backup search index
podman cp mpi-server:/app/data/search_index ./search_index_backup

# Restore search index
podman cp ./search_index_backup mpi-server:/app/data/search_index
podman-compose restart mpi-server
```

## Security Best Practices

1. **Use Strong Passwords**: Generate cryptographically strong passwords
2. **Enable SSL**: Use SSL for database connections in production
3. **Limit Network Exposure**: Only expose necessary ports
4. **Regular Updates**: Keep Podman images and dependencies updated
5. **Secrets Management**: Use Podman secrets or environment variable injection
6. **Run as Non-Root**: Container runs as `mpi` user (UID 1000)
7. **Resource Limits**: Set memory and CPU limits in production
8. **Log Management**: Rotate logs and avoid logging sensitive data

## Performance Tuning

### Database Connection Pool

```bash
# Adjust based on workload
DATABASE_MAX_CONNECTIONS=20
DATABASE_MIN_CONNECTIONS=5
```

### Search Index

```bash
# Increase cache for better search performance
SEARCH_CACHE_SIZE_MB=2048
```

### Container Resources

```yaml
services:
  mpi-server:
    deploy:
      resources:
        limits:
          cpus: '2'
          memory: 1G
        reservations:
          cpus: '1'
          memory: 512M
```

## Scaling

### Horizontal Scaling

For high-availability deployments:

1. **Load Balancer**: Use nginx or HAProxy in front of multiple MPI instances
2. **Shared Database**: All instances connect to same PostgreSQL
3. **Shared Search Index**: Use network-mounted search index or separate search service
4. **Stateless Design**: MPI server is stateless, scales horizontally

Example:
```bash
podman-compose up -d --scale mpi-server=3
```

### Vertical Scaling

Increase resources for single instance:

```yaml
services:
  mpi-server:
    deploy:
      resources:
        limits:
          cpus: '4'
          memory: 4G
```

## Next Steps

- Set up CI/CD pipeline for automated deployments
- Configure monitoring with Prometheus and Grafana
- Implement authentication and authorization
- Set up log aggregation (ELK stack or similar)
- Configure automated backups
- Implement disaster recovery procedures
